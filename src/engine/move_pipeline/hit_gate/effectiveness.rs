//! The type effectiveness and immunity of a move against a target: the chart, Tera, Tera Shell,
//! Tar Shot, a Ring Target or an identification that lifts an immunity.

use crate::dex::{MoveCategory, ResolvedMove};
use crate::effects;
use crate::engine::damage::HitBlockReason;
use crate::engine::move_pipeline::pipeline::MovePipeline;
use crate::ids::PokemonId;
use crate::rules::Fraction;

impl MovePipeline<'_> {
    pub(in crate::engine::move_pipeline) fn type_effectiveness(
        &self,
        target: PokemonId,
        move_def: &ResolvedMove,
    ) -> Fraction {
        self.state.pokemon(target).map_or(Fraction::ONE, |pokemon| {
            if stellar_against_tera(pokemon, move_def) {
                return Fraction::new(2, 1);
            }
            crate::engine::types_of(self.state, self.rules, pokemon)
                .iter()
                .fold(Fraction::ONE, |current, defender| {
                    current.multiply(effectiveness_against(
                        self.state, self.rules, move_def, defender,
                    ))
                })
                .multiply(tar_shot_factor(pokemon, move_def))
        })
    }
}

/// Whether `target` is a Terapagos in its Terastal forme whose Tera Shell runs (Showdown
/// `Pokemon#runEffectiveness`: `species.name === 'Terapagos-Terastal' && hasAbility('Tera Shell')
/// && !suppressingAbility(this)` — the ability has no handler of its own, R-M9-45).
pub(crate) fn tera_shell_holds(
    state: &crate::state::BattleState,
    rules: &crate::rules::ResolvedRules,
    target: PokemonId,
) -> bool {
    state.pokemon(target).is_some_and(|pokemon| {
        crate::engine::species_of(pokemon) == Some(crate::ids::SpeciesId::TERAPAGOS_TERASTAL)
            && crate::engine::ability_running(state, rules, pokemon)
                == Some(crate::ids::AbilityId::TERA_SHELL)
    })
}

/// Tera Shell takes the move as not very effective (`runEffectiveness` returns -1): a damaging
/// move but Struggle, one the holder is not immune to and that is not already not very
/// effective, while the holder is at full HP (R-M9-45).
pub(crate) fn tera_shell_resists(
    state: &crate::state::BattleState,
    rules: &crate::rules::ResolvedRules,
    target: PokemonId,
    move_def: &ResolvedMove,
    effectiveness: Fraction,
) -> bool {
    tera_shell_holds(state, rules, target)
        && move_def.category != MoveCategory::Status
        && move_def.id != crate::ids::MoveId::STRUGGLE
        && !effectiveness.is_zero()
        && effectiveness.numerator >= effectiveness.denominator
        && state
            .pokemon(target)
            .is_some_and(|pokemon| pokemon.hp >= pokemon.max_hp)
}

/// Showdown `runEffectiveness(move)` as a factor: the move against each of the target's types, a
/// type the chart makes immune counting as neutral (`getEffectiveness`), Tar Shot's step
/// included. With `type_immunity`'s block it is Wonder Guard's whole question.
pub(crate) fn chart_effectiveness(
    state: &crate::state::BattleState,
    rules: &crate::rules::ResolvedRules,
    target: PokemonId,
    move_def: &ResolvedMove,
) -> Fraction {
    state.pokemon(target).map_or(Fraction::ONE, |pokemon| {
        if stellar_against_tera(pokemon, move_def) {
            return Fraction::new(2, 1);
        }
        crate::engine::types_of(state, rules, pokemon)
            .iter()
            .fold(Fraction::ONE, |current, defender| {
                let modifier = effectiveness_against(state, rules, move_def, defender);
                current.multiply(if modifier.is_zero() {
                    Fraction::ONE
                } else {
                    modifier
                })
            })
            .multiply(tar_shot_factor(pokemon, move_def))
    })
}

/// Showdown `runEffectiveness`'s first step (DESIGN.md §44.1): a Stellar-type move against a
/// Terastallized target is super effective whatever its types are.
fn stellar_against_tera(pokemon: &crate::state::PokemonState, move_def: &ResolvedMove) -> bool {
    pokemon.terastallized.is_some() && move_def.move_type == crate::dex::PokemonType::Stellar
}

/// Tar Shot's `onEffectiveness` (priority -2, after the move's own): a Fire move is one step
/// more effective against the holder's first type — twice the whole.
fn tar_shot_factor(pokemon: &crate::state::PokemonState, move_def: &ResolvedMove) -> Fraction {
    if move_def.move_type == crate::dex::PokemonType::Fire
        && pokemon
            .volatiles
            .contains(crate::state::VolatileConditionKind::TarShot)
    {
        Fraction::new(2, 1)
    } else {
        Fraction::ONE
    }
}

/// The move's modifier against each of the target's types that it is not neutral against,
/// type by type — an immunity the hit got past counts as neutral (Gen 4's cartridge meets them
/// one at a time, `BattleSystem_ApplyTypeChart`).
pub(in crate::engine::move_pipeline) fn type_factors(
    state: &crate::state::BattleState,
    rules: &crate::rules::ResolvedRules,
    target: PokemonId,
    move_def: &ResolvedMove,
) -> Vec<(crate::dex::PokemonType, Fraction)> {
    state.pokemon(target).map_or_else(Vec::new, |pokemon| {
        crate::engine::types_of(state, rules, pokemon)
            .iter()
            .map(|defending| {
                (
                    defending,
                    effectiveness_against(state, rules, move_def, defending),
                )
            })
            .filter(|(_, factor)| !factor.is_zero() && factor.numerator != factor.denominator)
            .collect()
    })
}

/// The move's modifier against one defending type (Showdown `runEffectiveness`, per type): the
/// chart's, then the move's own `onEffectiveness`, then Delta Stream's (priority −1: a damaging
/// move is only neutral against a Flying type it would hit super effectively).
fn effectiveness_against(
    state: &crate::state::BattleState,
    rules: &crate::rules::ResolvedRules,
    move_def: &ResolvedMove,
    defender: crate::dex::PokemonType,
) -> Fraction {
    let factor = own_effectiveness_against(rules, move_def, defender);
    if defender == crate::dex::PokemonType::Flying
        && move_def.category != crate::dex::MoveCategory::Status
        && factor.numerator > factor.denominator
        && crate::engine::weather::strong_winds_blow(state, rules)
    {
        return Fraction::ONE;
    }
    factor
}

fn own_effectiveness_against(
    rules: &crate::rules::ResolvedRules,
    move_def: &ResolvedMove,
    defender: crate::dex::PokemonType,
) -> Fraction {
    let chart = rules.type_chart.effectiveness(move_def.move_type, defender);
    let chart = if chart.is_zero() && move_def.flags.immunity_ignored {
        Fraction::ONE
    } else {
        chart
    };
    match move_def.behavior.effectiveness {
        Some(effects::moves::TypeEffectiveness::AlsoAs(extra)) => {
            chart.multiply(rules.type_chart.effectiveness(extra, defender))
        }
        Some(effects::moves::TypeEffectiveness::SuperEffectiveOn(weak)) if weak == defender => {
            Fraction::new(2, 1)
        }
        _ => chart,
    }
}

/// Foresight / Odor Sleuth's and Miracle Eye's `onNegateImmunity` (DESIGN.md §41.5): the
/// identified Ghost holder is not immune to Normal and Fighting moves, the identified Dark one to
/// Psychic moves.
fn identified_negates(
    state: &crate::state::BattleState,
    rules: &crate::rules::ResolvedRules,
    pokemon: &crate::state::PokemonState,
    move_type: crate::dex::PokemonType,
) -> bool {
    use crate::dex::PokemonType;
    use crate::state::VolatileConditionKind;
    let types = crate::engine::types_of(state, rules, pokemon);
    (pokemon.volatiles.contains(VolatileConditionKind::Foresight)
        && matches!(move_type, PokemonType::Normal | PokemonType::Fighting)
        && types.contains(PokemonType::Ghost))
        || (pokemon
            .volatiles
            .contains(VolatileConditionKind::MiracleEye)
            && move_type == PokemonType::Psychic
            && types.contains(PokemonType::Dark))
}

/// The hit gate's type-immunity step for a move that checks the type chart: the effectiveness,
/// and what makes the target immune — a zero effectiveness, or a Ground move against a target
/// that is not grounded (Showdown `runImmunity` → `isGrounded`: Levitate lifts its holder;
/// Showdown hard-codes it there rather than in a callback of the ability, so a status move,
/// which skips this step, is not stopped by it). A Ring Target holder
/// (`negates_type_immunity`, Showdown `NegateImmunity`) is immune to nothing but a Ground move
/// through Levitate; an identified one (`identified_negates`) to nothing that move's type would
/// otherwise be. Shared with the replay driver.
pub fn type_immunity(
    state: &crate::state::BattleState,
    rules: &crate::rules::ResolvedRules,
    target: PokemonId,
    move_def: &ResolvedMove,
) -> (Fraction, Option<HitBlockReason>) {
    if !move_def.flags.type_immunity {
        return (Fraction::ONE, None);
    }
    let Some(pokemon) = state.pokemon(target) else {
        return (Fraction::ONE, None);
    };
    // A Stellar-type move against a Terastallized target is super effective whatever its types
    // (Showdown `runEffectiveness`, DESIGN.md §44.6).
    if stellar_against_tera(pokemon, move_def) {
        return (Fraction::new(2, 1), None);
    }
    // Disguise and Ice Face (`onEffectiveness`) make the move neutral on the whole forme, but
    // only where the chart is not already an immunity (`if (!target.runImmunity(move)) return;`)
    // and only for the moves the forme takes whole: any damaging one for Disguise, a physical
    // one for Ice Face (`move.category !== 'Physical'`: a special Max Flare stays super
    // effective on Eiscue) — not one that strikes a Substitute in front of it (`hitSub`,
    // R-M10-78: a Rock move on Eiscue's Substitute is super effective).
    let undisguised = crate::engine::ability_handler(state, rules, pokemon, |b| b.absorbing)
        .is_some_and(|absorbing| absorbing.answers_before_the_hit(state, rules, target, move_def));
    // The `Effectiveness` event after the chart, on every way past it: Disguise's or Ice Face's
    // 0 ends it (`runEvent` stops at a falsy value), else Tar Shot adds its step (priority -2).
    let effectiveness_event = |chart: Fraction| {
        if undisguised {
            Fraction::ONE
        } else {
            chart.multiply(tar_shot_factor(pokemon, move_def))
        }
    };
    let chart = crate::engine::types_of(state, rules, pokemon).iter().fold(
        Fraction::ONE,
        |current, defender| {
            current.multiply(effectiveness_against(state, rules, move_def, defender))
        },
    );
    let type_effectiveness = if chart.is_zero() {
        chart
    } else {
        effectiveness_event(chart)
    };
    // The chart's effectiveness ignores immunities (Showdown `getEffectiveness`): a type the
    // move cannot affect counts as neutral once nothing stops the move — a Ring Target's
    // holder's, Tar Shot's step included.
    let past_immunities = || {
        effectiveness_event(crate::engine::types_of(state, rules, pokemon).iter().fold(
            Fraction::ONE,
            |current, defender| {
                let modifier = effectiveness_against(state, rules, move_def, defender);
                current.multiply(if modifier.is_zero() {
                    Fraction::ONE
                } else {
                    modifier
                })
            },
        ))
    };
    let negates = crate::engine::item_handler(state, rules, target, |b| b.negates_type_immunity)
        || identified_negates(state, rules, pokemon, move_def.move_type);
    if move_def.move_type == crate::dex::PokemonType::Ground {
        // A Ground move's immunity is groundedness alone, so a Flying type rooted by Ingrain
        // or held down by an Iron Ball takes it neutrally — the whole hit, from Gen 5, for the
        // Iron Ball holder (its `onEffectiveness`). Thousand Arrows reaches one off the ground
        // as well: a Flying type there takes it neutrally whatever its other type (the move's
        // `onEffectiveness` returns 0 for each of its types).
        let reaches_the_airborne = move_def.behavior.effectiveness
            == Some(effects::moves::TypeEffectiveness::GroundReachesTheAirborne);
        if !crate::engine::environment::grounded_negating(state, rules, pokemon, negates)
            && reaches_the_airborne
        {
            let flying = crate::engine::types_of(state, rules, pokemon)
                .contains(crate::dex::PokemonType::Flying);
            return (
                if flying {
                    Fraction::ONE
                } else {
                    past_immunities()
                },
                None,
            );
        }
        if crate::engine::environment::grounded_negating(state, rules, pokemon, negates) {
            // Iron Ball's `onEffectiveness` steps aside under Ingrain and Gravity.
            let neutral = crate::engine::types_of(state, rules, pokemon)
                .contains(crate::dex::PokemonType::Flying)
                && !pokemon
                    .volatiles
                    .contains(crate::state::VolatileConditionKind::Ingrain)
                && !state
                    .field
                    .contains(crate::state::FieldConditionKind::Gravity)
                && crate::engine::item_handler(state, rules, target, |b| {
                    b.flying_holder_takes_ground_neutrally
                });
            return (
                if neutral {
                    Fraction::ONE
                } else {
                    past_immunities()
                },
                None,
            );
        }
        // Off the ground with a chart that lets the move through: by Levitate, which the
        // `-immune` names, or by an Air Balloon, Magnet Rise or Telekinesis, which it does not.
        let reason = if type_effectiveness.is_zero() && !negates {
            HitBlockReason::TypeImmunity
        } else if rules.hits.levitate_immunity_named
            && crate::engine::environment::grounding(state, rules, pokemon, negates)
                == crate::engine::environment::Grounding::Levitating
        {
            HitBlockReason::Ability(crate::ids::AbilityId::LEVITATE)
        } else {
            HitBlockReason::Airborne
        };
        return (type_effectiveness, Some(reason));
    }
    if negates {
        return (past_immunities(), None);
    }
    let reason = type_effectiveness
        .is_zero()
        .then_some(HitBlockReason::TypeImmunity);
    (type_effectiveness, reason)
}

/// The moves Max Guard lets through (Showdown `bypassesMaxGuard`, DESIGN.md §44.5). The two
/// G-Max moves it names are not in the snapshots.
pub(super) fn max_guard_bypasses(move_id: crate::ids::MoveId) -> bool {
    use crate::ids::MoveId as M;
    [
        M::ACUPRESSURE,
        M::AFTER_YOU,
        M::ALLY_SWITCH,
        M::AROMATHERAPY,
        M::AROMATIC_MIST,
        M::COACHING,
        M::CONFIDE,
        M::COPYCAT,
        M::CURSE,
        M::DECORATE,
        M::DOOM_DESIRE,
        M::FEINT,
        M::FUTURE_SIGHT,
        M::HEAL_BELL,
        M::HOLD_HANDS,
        M::HOWL,
        M::JUNGLE_HEALING,
        M::LIFE_DEW,
        M::MEAN_LOOK,
        M::PERISH_SONG,
        M::PLAY_NICE,
        M::POWER_TRICK,
        M::ROAR,
        M::ROLE_PLAY,
        M::TEARFUL_LOOK,
    ]
    .contains(&move_id)
}
