//! Each ability's behavior (`definition`): one lookup per ability, a table, with the small
//! constructors it is written with.

use super::behavior::{
    AbilityBehavior, AbilityUpdate, DealtHitStatus, Forecast, FormeGuard, HitReaction,
    ModifyOffenseHandler, StanceChange, StatusImmunity, TrapFilter, TypeChange, TypeChangeScope,
    UNORDERED_REACTION, VolatileGuard, VolatileGuardWhen,
};
use super::boosts::{
    AbilityBoost, AccuracyBoost, AccuracyModifier, AccuracyStep, AccuracyWhen, BoostModifier,
    BoostWhen, DamageBoost, DamageBoostWhen, DamageTaken, MoveEdit, MoveFlag, OffenseBoost,
    OffenseStats, SpeedBoost, SpeedWhen, WeatherEffect, WeatherReaction, WeightModifier,
};
use super::forme::{HpDenominator, SelfForme, SelfFormeRule};
use super::forme_ability::AbsorbingForme;
use super::huge_power::hustle_offense;
use super::tera::{
    embody_aspect_cornerstone, embody_aspect_hearthflame, embody_aspect_teal,
    embody_aspect_wellspring, teraform_zero,
};
use super::{
    ability_transfer, absorb, ally_boost, bad_dreams, berserk, charge_abilities, clear_body,
    contrary, cud_chew, drop_guard, entry_effects, faint_boosts, flash_fire, forme, forme_ability,
    frisk, harvest, hit_boosts, hit_reactions, huge_power, illusion, imposter, intimidate,
    lightning_rod, liquid_ooze, magic_guard, mold_breaker, moody, move_guards, natural_cure,
    neutralizing_gas, opportunist, poison_heal, pressure, regenerator, ripen, rough_skin,
    screen_cleaner, self_faint, shed_skin, slow_start, speed_boost, stage_reactions,
    status_immunity, status_tricks, sturdy, supreme_overlord, synchronize, technician, telepathy,
    tera, terrain, toxic_debris, truant, types, unnerve, veils, weather, wind,
};
use crate::effects::moves::BasePowerChainHandler;
use crate::effects::{ResidualHandler, ResidualParticipant};
use crate::engine::{
    BattleContext, DamageResolutionHandler, DamagingHitReactionHandler, OrderedHandler,
};
use crate::ids::{AbilityId, PokemonId};
use crate::state::NonVolatileStatus;

/// Disguise's forme: Mimikyu's own, whole until a damaging move breaks it (DESIGN.md §43.4).
fn disguise() -> AbsorbingForme {
    AbsorbingForme {
        whole: crate::ids::SpeciesId::MIMIKYU,
        broken: crate::ids::SpeciesId::MIMIKYU_BUSTED,
        totem: Some((
            crate::ids::SpeciesId::MIMIKYU_TOTEM,
            crate::ids::SpeciesId::MIMIKYU_BUSTED_TOTEM,
        )),
        physical_only: false,
        break_cost: Some(crate::rules::Fraction::new(1, 8)),
    }
}

/// Ice Face's: only a physical move breaks it.
fn ice_face() -> AbsorbingForme {
    AbsorbingForme {
        whole: crate::ids::SpeciesId::EISCUE,
        broken: crate::ids::SpeciesId::EISCUE_NOICE,
        totem: None,
        physical_only: true,
        break_cost: None,
    }
}

/// A self-changing ability's residual (`onResidualOrder` 29).
fn forme_residual() -> ResidualParticipant {
    ResidualParticipant {
        kind: crate::rules::ResidualKind::FormeChange,
        handler: forme::residual as ResidualHandler,
    }
}

/// Zen Mode (DESIGN.md §43.4): Darmanitan's Zen forme, or the Galar one, decided by which base
/// forme the holder is.
fn zen_mode() -> SelfForme {
    SelfForme {
        holder: crate::ids::SpeciesId::DARMANITAN,
        rule: SelfFormeRule::ZenMode {
            at: HpDenominator::Half,
            other: crate::ids::SpeciesId::DARMANITAN_ZEN,
            galar: Some((
                crate::ids::SpeciesId::DARMANITAN_GALAR,
                crate::ids::SpeciesId::DARMANITAN_GALAR_ZEN,
            )),
        },
    }
}

/// A reaction to a damaging hit with no `onDamagingHitOrder` (after the ordered ones).
fn unordered_reaction(handler: crate::engine::DamagingHitReactionHandler) -> AbilityBehavior {
    AbilityBehavior {
        damaging_hit_reaction: Some(OrderedHandler::new(UNORDERED_REACTION, handler)),
        ..AbilityBehavior::default()
    }
}

/// An ability that keeps these statuses off its holder (`onSetStatus`) and cures them at the
/// next `Update` (`onUpdate`): Immunity, Insomnia, Limber … (DESIGN.md R270).
fn cures(statuses: &'static [NonVolatileStatus]) -> AbilityBehavior {
    AbilityBehavior {
        blocks_statuses: statuses,
        update: Some(AbilityUpdate::CureStatus(statuses)),
        ..AbilityBehavior::default()
    }
}

/// Sand Veil, Snow Cloak: ×0.8 to the accuracy of moves aimed at the holder in their weather,
/// and no damage from it.
fn evasive(weather: crate::state::WeatherKind) -> AbilityBehavior {
    AbilityBehavior {
        evasion_boost: Some(AccuracyBoost {
            when: AccuracyWhen::Weather(weather),
            modifier: AccuracyModifier::new(3277, 80, AccuracyStep::WeatherEvasion),
        }),
        weather_immunity: Some(weather),
        ..AbilityBehavior::default()
    }
}

/// A BasePower boost (`onBasePower` at `priority`).
fn power(when: BoostWhen, modifier: u32, priority: i16) -> AbilityBehavior {
    AbilityBehavior {
        base_power_boost: Some(AbilityBoost {
            when,
            modifier: BoostModifier::Fixed(modifier),
            priority,
        }),
        ..AbilityBehavior::default()
    }
}

/// An attacking-stat boost for moves of one type (`onModifyAtk` / `onModifySpA`, priority 5).
fn offense(move_type: crate::dex::PokemonType, modifier: BoostModifier) -> AbilityBehavior {
    AbilityBehavior {
        offense_boost: Some(OffenseBoost {
            stats: OffenseStats::Both,
            boost: AbilityBoost {
                when: BoostWhen::MoveType(move_type),
                modifier,
                priority: 5,
            },
        }),
        ..AbilityBehavior::default()
    }
}

/// Blaze, Overgrow, Torrent, Swarm: ×1.5 to moves of their type at a third of max HP or below
/// — Gen 3-4 on the base power (the gen4 mod's `onBasePower`, priority 2), Gen 5+ on the
/// attacking stat (priority 5); each generation's snapshot keeps the one it declares.
fn pinch(move_type: crate::dex::PokemonType) -> AbilityBehavior {
    let boost = |priority| AbilityBoost {
        when: BoostWhen::MoveTypeInAPinch(move_type),
        modifier: BoostModifier::Fixed(6144),
        priority,
    };
    AbilityBehavior {
        base_power_boost: Some(boost(2)),
        offense_boost: Some(OffenseBoost {
            stats: OffenseStats::Both,
            boost: boost(5),
        }),
        ..AbilityBehavior::default()
    }
}

/// An ability whose only effect edits the holder's moves (`onModifyMove`).
fn move_edit(edit: MoveEdit) -> AbilityBehavior {
    AbilityBehavior {
        move_edit: Some(edit),
        ..AbilityBehavior::default()
    }
}

/// Plus / Minus: ×1.5 Special Attack beside a Pokémon with `other` (`DamageRules::plus_minus`).
fn plus_minus(other: AbilityId) -> AbilityBehavior {
    AbilityBehavior {
        offense_boost: Some(OffenseBoost {
            stats: OffenseStats::SpecialAttack,
            boost: AbilityBoost {
                when: BoostWhen::PlusMinus { other },
                modifier: BoostModifier::Fixed(6144),
                priority: 5,
            },
        }),
        ..AbilityBehavior::default()
    }
}

/// A Ruin ability: `stat` of every Pokémon without it is ×0.75 in a damage calculation.
fn ruin(stat: crate::state::Stat) -> AbilityBehavior {
    AbilityBehavior {
        switch_in: Some(entry_effects::announce_unless_suppressed),
        ruin: Some(stat),
        ..AbilityBehavior::default()
    }
}

/// An -ate ability: Normal-type moves become `to`, boosted.
fn type_changer(to: crate::dex::PokemonType) -> AbilityBehavior {
    AbilityBehavior {
        modify_type: Some(TypeChange {
            scope: TypeChangeScope::NormalMoves,
            to,
        }),
        type_change_boost: true,
        ..AbilityBehavior::default()
    }
}

/// One lookup per ability yields its typed behavior. As the Dex grows this mapping should be
/// generated from effect metadata rather than maintained manually.
pub fn definition(ability: AbilityId) -> AbilityBehavior {
    match ability {
        AbilityId::AERILATE => type_changer(crate::dex::PokemonType::Flying),
        AbilityId::GALVANIZE => type_changer(crate::dex::PokemonType::Electric),
        AbilityId::PIXILATE => type_changer(crate::dex::PokemonType::Fairy),
        AbilityId::REFRIGERATE => type_changer(crate::dex::PokemonType::Ice),
        AbilityId::LIQUID_VOICE => AbilityBehavior {
            modify_type: Some(TypeChange {
                scope: TypeChangeScope::SoundMoves,
                to: crate::dex::PokemonType::Water,
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::NORMALIZE => AbilityBehavior {
            modify_type: Some(TypeChange {
                scope: TypeChangeScope::AllMoves,
                to: crate::dex::PokemonType::Normal,
            }),
            type_change_boost: true,
            ..AbilityBehavior::default()
        },
        AbilityId::ILLUSION => AbilityBehavior {
            illusion: true,
            ..unordered_reaction(illusion::damaging_hit)
        },
        AbilityId::IMPOSTER => AbilityBehavior {
            entry: Some(imposter::switch_in),
            ..AbilityBehavior::default()
        },
        AbilityId::INTIMIDATE => AbilityBehavior {
            switch_in: Some(intimidate::switch_in),
            announces: Some(crate::state::SwitchInAnnouncement::Intimidate),
            ..AbilityBehavior::default()
        },
        AbilityId::SCREEN_CLEANER => AbilityBehavior {
            switch_in: Some(screen_cleaner::switch_in),
            ..AbilityBehavior::default()
        },
        AbilityId::LIMBER => cures(&[NonVolatileStatus::Paralysis]),
        AbilityId::IMMUNITY => cures(&[NonVolatileStatus::Poison, NonVolatileStatus::Toxic]),
        AbilityId::WATER_VEIL => cures(&[NonVolatileStatus::Burn]),
        AbilityId::INSOMNIA | AbilityId::VITAL_SPIRIT => AbilityBehavior {
            blocks_volatiles: &[crate::state::VolatileConditionKind::Yawn],
            ..cures(&[NonVolatileStatus::Sleep])
        },
        AbilityId::MAGMA_ARMOR => AbilityBehavior {
            status_immunity: Some(StatusImmunity::Status(NonVolatileStatus::Freeze)),
            update: Some(AbilityUpdate::CureStatus(&[NonVolatileStatus::Freeze])),
            ..AbilityBehavior::default()
        },
        // Water moves at twice the attacking stat (`onModifyAtk` / `SpA`, no priority), Fire
        // moves against it at half (`onSourceModifyAtk` / `SpA`, priority 5).
        AbilityId::WATER_BUBBLE => AbilityBehavior {
            offense_boost: Some(OffenseBoost {
                stats: OffenseStats::Both,
                boost: AbilityBoost {
                    when: BoostWhen::MoveType(crate::dex::PokemonType::Water),
                    modifier: BoostModifier::Fixed(8192),
                    priority: 0,
                },
            }),
            foe_offense: Some(AbilityBoost {
                when: BoostWhen::MoveType(crate::dex::PokemonType::Fire),
                modifier: BoostModifier::Fixed(2048),
                priority: 5,
            }),
            ..cures(&[NonVolatileStatus::Burn])
        },
        AbilityId::THERMAL_EXCHANGE => AbilityBehavior {
            damaging_hit_reaction: unordered_reaction(status_immunity::thermal_exchange)
                .damaging_hit_reaction,
            ..cures(&[NonVolatileStatus::Burn])
        },
        AbilityId::TERAFORM_ZERO => AbilityBehavior {
            after_terastallization: Some(teraform_zero),
            ..AbilityBehavior::default()
        },
        AbilityId::OPPORTUNIST => AbilityBehavior {
            foe_after_boost: Some(opportunist::keep_a_foes_raise),
            any_switch_in: Some((-3, opportunist::copy_kept_raises)),
            any_after_move: Some(opportunist::copy_kept_raises),
            any_after_terastallization: Some(opportunist::copy_kept_raises),
            any_after_mega: Some(opportunist::copy_kept_raises),
            residual: Some(ResidualParticipant {
                kind: crate::rules::ResidualKind::Opportunist,
                handler: opportunist::copy_kept_raises,
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::PASTEL_VEIL => AbilityBehavior {
            switch_in: Some(status_immunity::pastel_veil_start),
            any_switch_in: Some((0, status_immunity::pastel_veil_start)),
            ally_try_set_status: Some(status_immunity::pastel_veil_ally),
            ..cures(&[NonVolatileStatus::Poison, NonVolatileStatus::Toxic])
        },
        AbilityId::OBLIVIOUS => AbilityBehavior {
            status_immunity: Some(StatusImmunity::Volatile(
                crate::state::VolatileConditionKind::Attract,
            )),
            try_hit: Some(status_immunity::oblivious_try_hit),
            try_stat_change: Some(drop_guard::oblivious),
            update: Some(AbilityUpdate::EndVolatiles(&[
                crate::state::VolatileConditionKind::Attract,
                crate::state::VolatileConditionKind::Taunt,
            ])),
            ..AbilityBehavior::default()
        },
        AbilityId::OWN_TEMPO => AbilityBehavior {
            blocks_volatiles: &[crate::state::VolatileConditionKind::Confusion],
            announces_blocked_confusion: true,
            try_stat_change: Some(drop_guard::own_tempo),
            update: Some(AbilityUpdate::EndVolatiles(&[
                crate::state::VolatileConditionKind::Confusion,
            ])),
            ..AbilityBehavior::default()
        },
        AbilityId::BLAZE => pinch(crate::dex::PokemonType::Fire),
        AbilityId::OVERGROW => pinch(crate::dex::PokemonType::Grass),
        AbilityId::TORRENT => pinch(crate::dex::PokemonType::Water),
        AbilityId::SWARM => pinch(crate::dex::PokemonType::Bug),
        AbilityId::IRON_FIST => power(BoostWhen::Flag(MoveFlag::Punch), 4915, 23),
        AbilityId::RECKLESS => power(BoostWhen::Recoil, 4915, 23),
        AbilityId::TOUGH_CLAWS => power(BoostWhen::Flag(MoveFlag::Contact), 5325, 21),
        AbilityId::STRONG_JAW => power(BoostWhen::Flag(MoveFlag::Bite), 6144, 19),
        AbilityId::MEGA_LAUNCHER => power(BoostWhen::Flag(MoveFlag::Pulse), 6144, 19),
        AbilityId::SHARPNESS => power(BoostWhen::Flag(MoveFlag::Slicing), 6144, 19),
        AbilityId::STEELWORKER => {
            offense(crate::dex::PokemonType::Steel, BoostModifier::Fixed(6144))
        }
        AbilityId::TRANSISTOR => {
            offense(crate::dex::PokemonType::Electric, BoostModifier::Transistor)
        }
        AbilityId::DRAGONS_MAW => {
            offense(crate::dex::PokemonType::Dragon, BoostModifier::Fixed(6144))
        }
        AbilityId::ROCKY_PAYLOAD => {
            offense(crate::dex::PokemonType::Rock, BoostModifier::Fixed(6144))
        }
        AbilityId::COMPOUND_EYES => AbilityBehavior {
            accuracy_boost: Some(AccuracyBoost {
                when: AccuracyWhen::Always,
                modifier: AccuracyModifier::new(5325, 130, AccuracyStep::CompoundEyes),
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::HUSTLE => AbilityBehavior {
            modify_offense: Some(OrderedHandler::new(
                5,
                hustle_offense as ModifyOffenseHandler,
            )),
            offense_on_stat: true,
            accuracy_boost: Some(AccuracyBoost {
                when: AccuracyWhen::Physical,
                modifier: AccuracyModifier::new(3277, 80, AccuracyStep::Hustle),
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::SAND_VEIL => evasive(crate::state::WeatherKind::Sandstorm),
        AbilityId::SNOW_CLOAK => evasive(crate::state::WeatherKind::Snow),
        AbilityId::TANGLED_FEET => AbilityBehavior {
            evasion_boost: Some(AccuracyBoost {
                when: AccuracyWhen::HolderConfused,
                modifier: AccuracyModifier::new(2048, 50, AccuracyStep::TangledFeet),
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::VICTORY_STAR => AbilityBehavior {
            ally_accuracy_boost: Some(4506),
            ..AbilityBehavior::default()
        },
        AbilityId::WONDER_SKIN => AbilityBehavior {
            status_accuracy: Some(50),
            ..AbilityBehavior::default()
        },
        AbilityId::NO_GUARD => AbilityBehavior {
            no_guard: true,
            ..AbilityBehavior::default()
        },
        AbilityId::FILTER | AbilityId::SOLID_ROCK | AbilityId::PRISM_ARMOR => AbilityBehavior {
            damage_taken: Some(DamageTaken::SuperEffective),
            ..AbilityBehavior::default()
        },
        AbilityId::MULTISCALE | AbilityId::SHADOW_SHIELD => AbilityBehavior {
            damage_taken: Some(DamageTaken::FullHp),
            ..AbilityBehavior::default()
        },
        AbilityId::ICE_SCALES => AbilityBehavior {
            damage_taken: Some(DamageTaken::Special),
            ..AbilityBehavior::default()
        },
        AbilityId::FLUFFY => AbilityBehavior {
            damage_taken: Some(DamageTaken::Fluffy),
            ..AbilityBehavior::default()
        },
        AbilityId::PUNK_ROCK => AbilityBehavior {
            damage_taken: Some(DamageTaken::Sound),
            ..power(BoostWhen::Flag(MoveFlag::Sound), 5325, 7)
        },
        AbilityId::THICK_FAT => {
            // Gen 3-4 on the power (the gen4 mod's `onSourceBasePower`), Gen 5+ on the
            // attacking stat; each generation's snapshot keeps the one it declares.
            let halved = |priority| AbilityBoost {
                when: BoostWhen::MoveTypes(&[
                    crate::dex::PokemonType::Fire,
                    crate::dex::PokemonType::Ice,
                ]),
                modifier: BoostModifier::Fixed(2048),
                priority,
            };
            AbilityBehavior {
                foe_base_power: Some(halved(1)),
                foe_offense: Some(halved(6)),
                ..AbilityBehavior::default()
            }
        }
        AbilityId::HEATPROOF => {
            // Gen 4-8 on the power (the gen8 mod's `onSourceBasePower`), Gen 9 on the attacking
            // stat; each generation's snapshot keeps the one it declares.
            let halved = |priority| AbilityBoost {
                when: BoostWhen::MoveType(crate::dex::PokemonType::Fire),
                modifier: BoostModifier::Fixed(2048),
                priority,
            };
            AbilityBehavior {
                foe_base_power: Some(halved(18)),
                foe_offense: Some(halved(6)),
                halves_status_damage: Some(NonVolatileStatus::Burn),
                ..AbilityBehavior::default()
            }
        }
        AbilityId::MARVEL_SCALE => AbilityBehavior {
            defense_boost: Some(AbilityBoost {
                when: BoostWhen::HolderStatused,
                modifier: BoostModifier::Fixed(6144),
                priority: 6,
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::FUR_COAT => AbilityBehavior {
            defense_boost: Some(AbilityBoost {
                when: BoostWhen::Always,
                modifier: BoostModifier::Fixed(8192),
                priority: 6,
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::GUTS => AbilityBehavior {
            offense_boost: Some(OffenseBoost {
                stats: OffenseStats::Attack,
                boost: AbilityBoost {
                    when: BoostWhen::HolderStatused,
                    modifier: BoostModifier::Fixed(6144),
                    priority: 5,
                },
            }),
            ignores_burn_drop: true,
            ..AbilityBehavior::default()
        },
        AbilityId::DEFEATIST => AbilityBehavior {
            offense_boost: Some(OffenseBoost {
                stats: OffenseStats::Both,
                boost: AbilityBoost {
                    when: BoostWhen::HolderAtHalfHp,
                    modifier: BoostModifier::Fixed(2048),
                    priority: 5,
                },
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::TOXIC_BOOST => power(BoostWhen::PoisonedAndPhysical, 6144, 19),
        AbilityId::FLARE_BOOST => power(BoostWhen::BurnedAndSpecial, 6144, 19),
        AbilityId::SAND_FORCE => AbilityBehavior {
            base_power_boost: Some(AbilityBoost {
                when: BoostWhen::WeatherAndTypes(
                    crate::state::WeatherKind::Sandstorm,
                    &[
                        crate::dex::PokemonType::Rock,
                        crate::dex::PokemonType::Ground,
                        crate::dex::PokemonType::Steel,
                    ],
                ),
                modifier: BoostModifier::Fixed(5325),
                priority: 21,
            }),
            weather_immunity: Some(crate::state::WeatherKind::Sandstorm),
            ..AbilityBehavior::default()
        },
        AbilityId::ANALYTIC => power(BoostWhen::MovesLast, 5325, 21),
        AbilityId::SNIPER => AbilityBehavior {
            damage_boost: Some(DamageBoost {
                when: DamageBoostWhen::Critical,
                modifier: 6144,
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::TINTED_LENS => AbilityBehavior {
            damage_boost: Some(DamageBoost {
                when: DamageBoostWhen::NotVeryEffective,
                modifier: 8192,
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::ADAPTABILITY => AbilityBehavior {
            stab_modifier: Some(crate::rules::Fraction::new(2, 1)),
            ..AbilityBehavior::default()
        },
        AbilityId::HUGE_POWER | AbilityId::PURE_POWER => AbilityBehavior {
            modify_offense: Some(OrderedHandler::new(
                5,
                huge_power::modify_offense as ModifyOffenseHandler,
            )),
            ..AbilityBehavior::default()
        },
        AbilityId::TECHNICIAN => AbilityBehavior {
            base_power: Some(OrderedHandler::new(
                30,
                technician::base_power as BasePowerChainHandler,
            )),
            ..AbilityBehavior::default()
        },
        AbilityId::WIND_POWER => AbilityBehavior {
            damaging_hit_reaction: Some(OrderedHandler::new(
                1,
                wind::wind_power as DamagingHitReactionHandler,
            )),
            side_condition_start: Some(wind::wind_power_tailwind),
            ..AbilityBehavior::default()
        },
        AbilityId::WIND_RIDER => AbilityBehavior {
            switch_in: Some(wind::wind_rider_entry),
            try_hit: Some(wind::wind_rider),
            absorb_reaction: Some(wind::wind_rider_absorb),
            side_condition_start: Some(wind::wind_rider_tailwind),
            ..AbilityBehavior::default()
        },
        AbilityId::SAP_SIPPER => AbilityBehavior {
            try_hit: Some(hit_boosts::sap_sipper),
            absorb_reaction: Some(hit_boosts::sap_sipper_absorb),
            ally_try_hit_side: Some(hit_boosts::sap_sipper_ally),
            ..AbilityBehavior::default()
        },
        AbilityId::ELECTROMORPHOSIS => AbilityBehavior {
            damaging_hit_reaction: Some(OrderedHandler::new(
                1,
                charge_abilities::electromorphosis as DamagingHitReactionHandler,
            )),
            ..AbilityBehavior::default()
        },
        AbilityId::ROUGH_SKIN => AbilityBehavior {
            damaging_hit_reaction: Some(OrderedHandler::new(
                1,
                rough_skin::rough_skin as DamagingHitReactionHandler,
            )),
            ..AbilityBehavior::default()
        },
        AbilityId::IRON_BARBS => AbilityBehavior {
            damaging_hit_reaction: Some(OrderedHandler::new(
                1,
                rough_skin::iron_barbs as DamagingHitReactionHandler,
            )),
            ..AbilityBehavior::default()
        },
        AbilityId::STURDY => AbilityBehavior {
            damage_resolution: Some(OrderedHandler::new(
                30,
                sturdy::damage_resolution as DamageResolutionHandler,
            )),
            ohko_immune: true,
            ..AbilityBehavior::default()
        },
        AbilityId::SUPER_LUCK => AbilityBehavior {
            crit_ratio_boost: 1,
            ..AbilityBehavior::default()
        },
        AbilityId::BATTLE_ARMOR | AbilityId::SHELL_ARMOR => AbilityBehavior {
            blocks_critical_hit: true,
            ..AbilityBehavior::default()
        },
        AbilityId::MAGIC_GUARD => AbilityBehavior {
            damage_resolution: Some(OrderedHandler::new(
                0,
                magic_guard::damage_resolution as DamageResolutionHandler,
            )),
            try_set_status: Some(magic_guard::try_set_status),
            ..AbilityBehavior::default()
        },
        // `onDamagePriority` 1.
        AbilityId::POISON_HEAL => AbilityBehavior {
            damage_resolution: Some(OrderedHandler::new(
                -1,
                poison_heal::damage_resolution as DamageResolutionHandler,
            )),
            ..AbilityBehavior::default()
        },
        AbilityId::PICKUP => AbilityBehavior {
            residual: Some(ResidualParticipant {
                kind: crate::rules::ResidualKind::Pickup,
                handler: pickup_residual as ResidualHandler,
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::MOODY => AbilityBehavior {
            residual: Some(ResidualParticipant {
                kind: crate::rules::ResidualKind::Moody,
                handler: moody::residual as ResidualHandler,
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::BAD_DREAMS => AbilityBehavior {
            residual: Some(ResidualParticipant {
                kind: crate::rules::ResidualKind::BadDreams,
                handler: bad_dreams::residual as ResidualHandler,
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::QUICK_FEET => AbilityBehavior {
            speed_boost: Some(SpeedBoost {
                when: SpeedWhen::Status,
                modifier: 6144,
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::CLEAR_BODY => AbilityBehavior {
            try_stat_change: Some(clear_body::try_stat_change),
            ..AbilityBehavior::default()
        },
        AbilityId::WHITE_SMOKE => AbilityBehavior {
            try_stat_change: Some(drop_guard::white_smoke),
            ..AbilityBehavior::default()
        },
        AbilityId::FULL_METAL_BODY => AbilityBehavior {
            try_stat_change: Some(drop_guard::full_metal_body),
            ..AbilityBehavior::default()
        },
        AbilityId::HYPER_CUTTER => AbilityBehavior {
            try_stat_change: Some(drop_guard::hyper_cutter),
            ..AbilityBehavior::default()
        },
        AbilityId::BIG_PECKS => AbilityBehavior {
            try_stat_change: Some(drop_guard::big_pecks),
            ..AbilityBehavior::default()
        },
        AbilityId::MIRROR_ARMOR => AbilityBehavior {
            reflects_stat_drops: true,
            ..AbilityBehavior::default()
        },
        // Gen 3-7 declare only `onTryAddVolatile`: the Intimidate guard is Gen 8+.
        AbilityId::INNER_FOCUS => AbilityBehavior {
            blocks_volatiles: &[crate::state::VolatileConditionKind::Flinch],
            try_stat_change: Some(drop_guard::inner_focus),
            ..AbilityBehavior::default()
        },
        AbilityId::STEADFAST => AbilityBehavior {
            flinch_boost: Some(crate::state::Stat::Speed),
            ..AbilityBehavior::default()
        },
        AbilityId::SHIELD_DUST => AbilityBehavior {
            shields_secondaries: true,
            ..AbilityBehavior::default()
        },
        AbilityId::EFFECT_SPORE => AbilityBehavior {
            hit_reaction: Some(HitReaction::EffectSpore),
            ..AbilityBehavior::default()
        },
        AbilityId::CURSED_BODY => AbilityBehavior {
            hit_reaction: Some(HitReaction::CursedBody),
            ..AbilityBehavior::default()
        },
        AbilityId::CUTE_CHARM => AbilityBehavior {
            hit_reaction: Some(HitReaction::CuteCharm),
            ..AbilityBehavior::default()
        },
        AbilityId::RIVALRY => AbilityBehavior {
            base_power_boost: Some(AbilityBoost {
                when: BoostWhen::BothGendered,
                modifier: BoostModifier::Rivalry,
                priority: 24,
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::POISON_TOUCH => AbilityBehavior {
            dealt_hit_status: Some(DealtHitStatus {
                status: NonVolatileStatus::Poison,
                contact_only: true,
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::TOXIC_CHAIN => AbilityBehavior {
            dealt_hit_status: Some(DealtHitStatus {
                status: NonVolatileStatus::Toxic,
                contact_only: false,
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::GOOEY | AbilityId::TANGLING_HAIR => AbilityBehavior {
            damaging_hit_reaction: Some(OrderedHandler::new(
                UNORDERED_REACTION,
                hit_reactions::slow_the_attacker as DamagingHitReactionHandler,
            )),
            ..AbilityBehavior::default()
        },
        AbilityId::COTTON_DOWN => AbilityBehavior {
            damaging_hit_reaction: Some(OrderedHandler::new(
                UNORDERED_REACTION,
                hit_reactions::cotton_down as DamagingHitReactionHandler,
            )),
            ..AbilityBehavior::default()
        },
        AbilityId::CONTRARY => AbilityBehavior {
            modify_stat_change: Some(contrary::contrary),
            ..AbilityBehavior::default()
        },
        // Gen 4 declares `onModifyBoost` (the gen4 mod), later generations `onChangeBoost`.
        AbilityId::SIMPLE => AbilityBehavior {
            modify_stat_change: Some(contrary::simple),
            doubles_read_stages: true,
            ..AbilityBehavior::default()
        },
        AbilityId::LIGHTNING_ROD => AbilityBehavior {
            try_hit: Some(lightning_rod::lightning_rod_try_hit),
            absorb_reaction: Some(lightning_rod::absorb),
            redirect_type: Some(crate::dex::PokemonType::Electric),
            ..AbilityBehavior::default()
        },
        AbilityId::STORM_DRAIN => AbilityBehavior {
            try_hit: Some(lightning_rod::storm_drain_try_hit),
            absorb_reaction: Some(lightning_rod::absorb),
            redirect_type: Some(crate::dex::PokemonType::Water),
            ..AbilityBehavior::default()
        },
        AbilityId::DROUGHT => AbilityBehavior {
            switch_in: Some(weather::drought),
            announces: Some(crate::state::SwitchInAnnouncement::Weather),
            ..AbilityBehavior::default()
        },
        AbilityId::DRIZZLE => AbilityBehavior {
            switch_in: Some(weather::drizzle),
            announces: Some(crate::state::SwitchInAnnouncement::Weather),
            ..AbilityBehavior::default()
        },
        AbilityId::SAND_STREAM => AbilityBehavior {
            switch_in: Some(weather::sand_stream),
            announces: Some(crate::state::SwitchInAnnouncement::Weather),
            ..AbilityBehavior::default()
        },
        AbilityId::SNOW_WARNING => AbilityBehavior {
            switch_in: Some(weather::snow_warning),
            announces: Some(crate::state::SwitchInAnnouncement::Weather),
            ..AbilityBehavior::default()
        },
        AbilityId::STATIC => AbilityBehavior {
            contact_status: Some(NonVolatileStatus::Paralysis),
            ..AbilityBehavior::default()
        },
        AbilityId::FLAME_BODY => AbilityBehavior {
            contact_status: Some(NonVolatileStatus::Burn),
            ..AbilityBehavior::default()
        },
        AbilityId::POISON_POINT => AbilityBehavior {
            contact_status: Some(NonVolatileStatus::Poison),
            ..AbilityBehavior::default()
        },
        AbilityId::SYNCHRONIZE => AbilityBehavior {
            after_set_status: Some(synchronize::after_set_status),
            ..AbilityBehavior::default()
        },
        AbilityId::SHED_SKIN => AbilityBehavior {
            residual: Some(ResidualParticipant {
                kind: crate::rules::ResidualKind::ShedSkin,
                handler: shed_skin::residual as ResidualHandler,
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::FLOWER_GIFT => AbilityBehavior {
            switch_in: Some(weather::flower_gift),
            switch_in_priority: -2,
            flower_gift: true,
            ..AbilityBehavior::default()
        },
        AbilityId::FORECAST => AbilityBehavior {
            switch_in: Some(weather::forecast),
            forecast: Some(Forecast {
                holder: crate::ids::SpeciesId::CASTFORM,
                sun: crate::ids::SpeciesId::CASTFORM_SUNNY,
                rain: crate::ids::SpeciesId::CASTFORM_RAINY,
                snow: crate::ids::SpeciesId::CASTFORM_SNOWY,
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::STANCE_CHANGE => {
            let stance = Some(StanceChange {
                attack: crate::ids::SpeciesId::AEGISLASH_BLADE,
                shield: crate::ids::SpeciesId::AEGISLASH,
                shield_move: crate::ids::MoveId::KINGS_SHIELD,
            });
            AbilityBehavior {
                before_move_stance: stance,
                move_stance: stance,
                ..AbilityBehavior::default()
            }
        }
        AbilityId::ZEN_MODE => AbilityBehavior {
            residual: Some(forme_residual()),
            self_forme: Some(zen_mode()),
            ..AbilityBehavior::default()
        },
        AbilityId::SCHOOLING => AbilityBehavior {
            switch_in: Some(forme::enter),
            // `onSwitchInPriority` −1.
            switch_in_priority: -1,
            residual: Some(forme_residual()),
            self_forme: Some(SelfForme {
                holder: crate::ids::SpeciesId::WISHIWASHI,
                rule: SelfFormeRule::Threshold {
                    at: HpDenominator::Quarter,
                    high: crate::ids::SpeciesId::WISHIWASHI_SCHOOL,
                    min_level: 20,
                },
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::SHIELDS_DOWN => AbilityBehavior {
            switch_in: Some(forme::enter),
            // `onSwitchInPriority` −1.
            switch_in_priority: -1,
            residual: Some(forme_residual()),
            self_forme: Some(SelfForme {
                holder: crate::ids::SpeciesId::MINIOR,
                rule: SelfFormeRule::Threshold {
                    at: HpDenominator::Half,
                    high: crate::ids::SpeciesId::MINIOR_METEOR,
                    min_level: 1,
                },
            }),
            // Its Meteor forme takes no status and no Yawn.
            in_forme_blocks: Some(FormeGuard {
                forme: crate::ids::SpeciesId::MINIOR_METEOR,
                statuses: &[
                    NonVolatileStatus::Burn,
                    NonVolatileStatus::Paralysis,
                    NonVolatileStatus::Poison,
                    NonVolatileStatus::Toxic,
                    NonVolatileStatus::Sleep,
                    NonVolatileStatus::Freeze,
                ],
                volatiles: &[crate::state::VolatileConditionKind::Yawn],
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::HUNGER_SWITCH => AbilityBehavior {
            residual: Some(forme_residual()),
            self_forme: Some(SelfForme {
                holder: crate::ids::SpeciesId::MORPEKO,
                rule: SelfFormeRule::Toggle {
                    other: crate::ids::SpeciesId::MORPEKO_HANGRY,
                },
            }),
            ..AbilityBehavior::default()
        },
        // Tera Shift (DESIGN.md §44.6): the switch-in change into Terapagos's Terastal forme;
        // `onSwitchInPriority: 2`.
        AbilityId::TERA_SHIFT => AbilityBehavior {
            switch_in: Some(tera::tera_shift),
            switch_in_priority: 2,
            ..AbilityBehavior::default()
        },
        // Embody Aspect, the four `-Tera` formes' own: the stat its `onStart` raises once.
        AbilityId::EMBODY_ASPECT_TEAL => AbilityBehavior {
            switch_in: Some(embody_aspect_teal),
            ..AbilityBehavior::default()
        },
        AbilityId::EMBODY_ASPECT_WELLSPRING => AbilityBehavior {
            switch_in: Some(embody_aspect_wellspring),
            ..AbilityBehavior::default()
        },
        AbilityId::EMBODY_ASPECT_HEARTHFLAME => AbilityBehavior {
            switch_in: Some(embody_aspect_hearthflame),
            ..AbilityBehavior::default()
        },
        AbilityId::EMBODY_ASPECT_CORNERSTONE => AbilityBehavior {
            switch_in: Some(embody_aspect_cornerstone),
            ..AbilityBehavior::default()
        },
        AbilityId::POWER_CONSTRUCT => AbilityBehavior {
            residual: Some(forme_residual()),
            self_forme: Some(SelfForme {
                holder: crate::ids::SpeciesId::ZYGARDE,
                rule: SelfFormeRule::PowerConstruct {
                    at: HpDenominator::Half,
                    other: crate::ids::SpeciesId::ZYGARDE_COMPLETE,
                },
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::DISGUISE => AbilityBehavior {
            absorbing: Some(disguise()),
            update: Some(AbilityUpdate::BustedForme(disguise())),
            damage_resolution: Some(OrderedHandler {
                // `onDamagePriority` 1: before Sturdy's −30 and Focus Sash's 40.
                priority: 1,
                handler: forme_ability::absorb_damage,
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::ICE_FACE => AbilityBehavior {
            absorbing: Some(ice_face()),
            update: Some(AbilityUpdate::BustedForme(ice_face())),
            switch_in: Some(forme_ability::ice_face_weather),
            // `onSwitchInPriority` −2.
            switch_in_priority: -2,
            weather_change: Some(forme_ability::ice_face_weather),
            damage_resolution: Some(OrderedHandler {
                priority: 1,
                handler: forme_ability::absorb_damage,
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::GULP_MISSILE => AbilityBehavior {
            gulp_missile: true,
            // No `onDamagingHitOrder`: after an ordered reaction, Rocky Helmet's (R-M11-136).
            damaging_hit_reaction: Some(OrderedHandler::new(
                UNORDERED_REACTION,
                forme_ability::gulp_missile_spit,
            )),
            source_try_primary_hit: Some(forme_ability::gulp_missile_surf),
            ..AbilityBehavior::default()
        },
        AbilityId::BATTLE_BOND => AbilityBehavior {
            battle_bond: true,
            source_after_faint: Some(forme_ability::battle_bond),
            ..AbilityBehavior::default()
        },
        // `onSwitchIn`, not `onStart`: the Hero forme taken as it leaves starts the ability
        // anew, unannounced (R-M10-40).
        AbilityId::ZERO_TO_HERO => AbilityBehavior {
            zero_to_hero: true,
            entry: Some(forme_ability::zero_to_hero_in),
            switch_out: Some(forme_ability::zero_to_hero_out),
            ..AbilityBehavior::default()
        },
        AbilityId::COMMANDER => AbilityBehavior {
            commander: true,
            update: Some(AbilityUpdate::Commander),
            switch_in: Some(forme_ability::commander),
            // `onAnySwitchInPriority` −2.
            any_switch_in: Some((-2, forme_ability::commander)),
            ..AbilityBehavior::default()
        },
        AbilityId::MIMICRY => AbilityBehavior {
            switch_in: Some(terrain::mimicry),
            mimicry: true,
            ..AbilityBehavior::default()
        },
        AbilityId::DESOLATE_LAND => strong_weather(crate::state::WeatherKind::Sun),
        AbilityId::PRIMORDIAL_SEA => strong_weather(crate::state::WeatherKind::Rain),
        AbilityId::DELTA_STREAM => strong_weather(crate::state::WeatherKind::StrongWinds),
        AbilityId::AIR_LOCK | AbilityId::CLOUD_NINE => AbilityBehavior {
            switch_in: Some(weather::suppress_weather),
            entry: Some(entry_effects::announce),
            suppresses_weather: true,
            ..AbilityBehavior::default()
        },
        AbilityId::CHLOROPHYLL => speedy(crate::state::WeatherKind::Sun),
        AbilityId::SWIFT_SWIM => speedy(crate::state::WeatherKind::Rain),
        AbilityId::SLUSH_RUSH => speedy(crate::state::WeatherKind::Snow),
        AbilityId::SAND_RUSH => AbilityBehavior {
            weather_immunity: Some(crate::state::WeatherKind::Sandstorm),
            ..speedy(crate::state::WeatherKind::Sandstorm)
        },
        AbilityId::DRY_SKIN => AbilityBehavior {
            try_hit: Some(absorb::dry_skin),
            absorb_reaction: Some(absorb::heal_quarter),
            foe_base_power: Some(AbilityBoost {
                when: BoostWhen::MoveTypes(&[crate::dex::PokemonType::Fire]),
                modifier: BoostModifier::Fixed(5120),
                priority: 17,
            }),
            weather_reactions: &[
                WeatherReaction {
                    weather: crate::state::WeatherKind::Rain,
                    effect: WeatherEffect::Heal(8),
                },
                WeatherReaction {
                    weather: crate::state::WeatherKind::Sun,
                    effect: WeatherEffect::Damage(8),
                },
            ],
            ..AbilityBehavior::default()
        },
        // Gen 3: a residual (10.3); Gen 4+: an `onWeather`.
        AbilityId::RAIN_DISH => AbilityBehavior {
            residual: Some(ResidualParticipant {
                kind: crate::rules::ResidualKind::RainDish,
                handler: weather::rain_dish as ResidualHandler,
            }),
            weather_reactions: &[WeatherReaction {
                weather: crate::state::WeatherKind::Rain,
                effect: WeatherEffect::Heal(16),
            }],
            ..AbilityBehavior::default()
        },
        AbilityId::ICE_BODY => AbilityBehavior {
            weather_immunity: Some(crate::state::WeatherKind::Snow),
            weather_reactions: &[WeatherReaction {
                weather: crate::state::WeatherKind::Snow,
                effect: WeatherEffect::Heal(16),
            }],
            ..AbilityBehavior::default()
        },
        // Gen 4: an `onWeather`; Gen 5+: a residual (5.3).
        AbilityId::HYDRATION => AbilityBehavior {
            residual: Some(ResidualParticipant {
                kind: crate::rules::ResidualKind::Hydration,
                handler: weather::hydration as ResidualHandler,
            }),
            weather_reactions: &[WeatherReaction {
                weather: crate::state::WeatherKind::Rain,
                effect: WeatherEffect::CureStatus,
            }],
            ..AbilityBehavior::default()
        },
        AbilityId::SOLAR_POWER => AbilityBehavior {
            offense_boost: Some(OffenseBoost {
                stats: OffenseStats::SpecialAttack,
                boost: AbilityBoost {
                    when: BoostWhen::Weather(crate::state::WeatherKind::Sun),
                    modifier: BoostModifier::Fixed(6144),
                    priority: 5,
                },
            }),
            weather_reactions: &[WeatherReaction {
                weather: crate::state::WeatherKind::Sun,
                effect: WeatherEffect::Damage(8),
            }],
            ..AbilityBehavior::default()
        },
        AbilityId::PROTOSYNTHESIS => AbilityBehavior {
            switch_in: Some(weather::protosynthesis),
            switch_in_priority: -2,
            protosynthesis: true,
            ..AbilityBehavior::default()
        },
        // Showdown gives `onDamagingHit` no order: after every ordered reaction.
        AbilityId::DAMP => AbilityBehavior {
            damp: true,
            ..AbilityBehavior::default()
        },
        AbilityId::SHADOW_TAG => AbilityBehavior {
            traps_foes: Some(TrapFilter::Anyone),
            ..AbilityBehavior::default()
        },
        AbilityId::ARENA_TRAP => AbilityBehavior {
            traps_foes: Some(TrapFilter::Grounded),
            ..AbilityBehavior::default()
        },
        // Gen 3 declares `onAny…` (allies too), later generations `onFoe…`: the generation's
        // data keeps one of the two.
        AbilityId::MAGNET_PULL => AbilityBehavior {
            traps_foes: Some(TrapFilter::SteelType),
            traps_any: Some(TrapFilter::SteelType),
            ..AbilityBehavior::default()
        },
        AbilityId::AFTERMATH => AbilityBehavior {
            damaging_hit_reaction: Some(OrderedHandler::new(
                1,
                self_faint::aftermath as DamagingHitReactionHandler,
            )),
            ..AbilityBehavior::default()
        },
        AbilityId::MUMMY => AbilityBehavior {
            damaging_hit_reaction: Some(OrderedHandler::new(
                i16::MAX,
                ability_transfer::mummy as DamagingHitReactionHandler,
            )),
            ..AbilityBehavior::default()
        },
        AbilityId::LINGERING_AROMA => AbilityBehavior {
            damaging_hit_reaction: Some(OrderedHandler::new(
                i16::MAX,
                ability_transfer::lingering_aroma as DamagingHitReactionHandler,
            )),
            ..AbilityBehavior::default()
        },
        AbilityId::WANDERING_SPIRIT => AbilityBehavior {
            damaging_hit_reaction: Some(OrderedHandler::new(
                i16::MAX,
                ability_transfer::wandering_spirit as DamagingHitReactionHandler,
            )),
            ..AbilityBehavior::default()
        },
        AbilityId::TRUANT => AbilityBehavior {
            truant: true,
            switch_in: Some(truant::switch_in),
            residual: Some(ResidualParticipant {
                kind: crate::rules::ResidualKind::Truant,
                handler: truant::residual as ResidualHandler,
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::TRACE => AbilityBehavior {
            trace: true,
            announces: Some(crate::state::SwitchInAnnouncement::Trace),
            ..AbilityBehavior::default()
        },
        AbilityId::RECEIVER | AbilityId::POWER_OF_ALCHEMY => AbilityBehavior {
            ally_faint: Some(ability_transfer::receiver),
            ..AbilityBehavior::default()
        },
        AbilityId::PERISH_BODY => AbilityBehavior {
            damaging_hit_reaction: Some(OrderedHandler::new(
                i16::MAX,
                self_faint::perish_body as DamagingHitReactionHandler,
            )),
            ..AbilityBehavior::default()
        },
        AbilityId::INNARDS_OUT => AbilityBehavior {
            damaging_hit_reaction: Some(OrderedHandler::new(
                1,
                self_faint::innards_out as DamagingHitReactionHandler,
            )),
            ..AbilityBehavior::default()
        },
        AbilityId::SAND_SPIT => AbilityBehavior {
            damaging_hit_reaction: Some(OrderedHandler::new(
                i16::MAX,
                weather::sand_spit as DamagingHitReactionHandler,
            )),
            ..AbilityBehavior::default()
        },
        AbilityId::TOXIC_DEBRIS => AbilityBehavior {
            damaging_hit_reaction: Some(OrderedHandler::new(
                i16::MAX,
                toxic_debris::damaging_hit as DamagingHitReactionHandler,
            )),
            ..AbilityBehavior::default()
        },
        AbilityId::GOOD_AS_GOLD => AbilityBehavior {
            try_hit: Some(status_tricks::good_as_gold),
            ..AbilityBehavior::default()
        },
        AbilityId::CURIOUS_MEDICINE => AbilityBehavior {
            switch_in: Some(status_tricks::curious_medicine),
            ..AbilityBehavior::default()
        },
        AbilityId::POISON_PUPPETEER => AbilityBehavior {
            any_after_set_status: Some(status_tricks::poison_puppeteer),
            ..AbilityBehavior::default()
        },
        AbilityId::HOSPITALITY => AbilityBehavior {
            switch_in: Some(entry_effects::hospitality),
            switch_in_priority: -2,
            ..AbilityBehavior::default()
        },
        AbilityId::COSTAR => AbilityBehavior {
            switch_in: Some(entry_effects::costar),
            switch_in_priority: -2,
            ..AbilityBehavior::default()
        },
        AbilityId::SUPERSWEET_SYRUP => AbilityBehavior {
            switch_in: Some(entry_effects::supersweet_syrup),
            ..AbilityBehavior::default()
        },
        AbilityId::DOWNLOAD => AbilityBehavior {
            switch_in: Some(stage_reactions::download),
            announces: Some(crate::state::SwitchInAnnouncement::Download),
            ..AbilityBehavior::default()
        },
        AbilityId::INTREPID_SWORD => AbilityBehavior {
            switch_in: Some(stage_reactions::intrepid_sword),
            ..AbilityBehavior::default()
        },
        AbilityId::DAUNTLESS_SHIELD => AbilityBehavior {
            switch_in: Some(stage_reactions::dauntless_shield),
            ..AbilityBehavior::default()
        },
        AbilityId::DEFIANT => AbilityBehavior {
            after_each_boost: Some(stage_reactions::defiant),
            ..AbilityBehavior::default()
        },
        AbilityId::COMPETITIVE => AbilityBehavior {
            after_each_boost: Some(stage_reactions::competitive),
            ..AbilityBehavior::default()
        },
        AbilityId::MOXIE | AbilityId::CHILLING_NEIGH => AbilityBehavior {
            source_after_faint: Some(faint_boosts::moxie),
            ..AbilityBehavior::default()
        },
        AbilityId::GRIM_NEIGH => AbilityBehavior {
            source_after_faint: Some(faint_boosts::grim_neigh),
            ..AbilityBehavior::default()
        },
        AbilityId::GLUTTONY => AbilityBehavior {
            gluttony: true,
            ..AbilityBehavior::default()
        },
        AbilityId::RIPEN => AbilityBehavior {
            ripen: true,
            modify_stat_change: Some(ripen::change_boost),
            ..AbilityBehavior::default()
        },
        AbilityId::CHEEK_POUCH => AbilityBehavior {
            eaten_berry_heal: Some(crate::rules::Fraction::new(1, 3)),
            ..AbilityBehavior::default()
        },
        AbilityId::CUD_CHEW => AbilityBehavior {
            chews_the_cud: true,
            residual: Some(ResidualParticipant {
                kind: crate::rules::ResidualKind::CudChew,
                handler: cud_chew::residual as ResidualHandler,
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::HARVEST => AbilityBehavior {
            residual: Some(ResidualParticipant {
                kind: crate::rules::ResidualKind::Harvest,
                handler: harvest::residual as ResidualHandler,
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::PROTEAN | AbilityId::LIBERO => AbilityBehavior {
            retypes_before_hit: true,
            ..AbilityBehavior::default()
        },
        // Gen 5+ after the move (`onAfterMoveSecondary`), Gen 3-4 on each hit (`onDamagingHit`):
        // each generation keeps the component it declares.
        AbilityId::COLOR_CHANGE => AbilityBehavior {
            retypes_after_move: true,
            damaging_hit_reaction: Some(OrderedHandler::new(
                UNORDERED_REACTION,
                types::color_change_on_hit as crate::engine::DamagingHitReactionHandler,
            )),
            ..AbilityBehavior::default()
        },
        AbilityId::BERSERK => AbilityBehavior {
            half_hp_boosts: Some(berserk::BERSERK),
            ..AbilityBehavior::default()
        },
        AbilityId::ANGER_SHELL => AbilityBehavior {
            half_hp_boosts: Some(berserk::ANGER_SHELL),
            ..AbilityBehavior::default()
        },
        AbilityId::UNNERVE => AbilityBehavior {
            switch_in: Some(unnerve::switch_in),
            switch_in_priority: 1,
            unnerve: true,
            ..AbilityBehavior::default()
        },
        // Mold Breaker, Teravolt, Turboblaze: announced as the holder comes in; every move it uses
        // ignores the others' breakable abilities.
        AbilityId::MOLD_BREAKER | AbilityId::TERAVOLT | AbilityId::TURBOBLAZE => AbilityBehavior {
            switch_in: Some(mold_breaker::switch_in),
            move_edit: Some(MoveEdit {
                ignores_abilities: true,
                ..MoveEdit::default()
            }),
            announces: Some(crate::state::SwitchInAnnouncement::MoldBreaker),
            ..AbilityBehavior::default()
        },
        // Pressure: announced as the holder comes in (Gen 4's announced flag,
        // `SWITCH_IN_CHECK_STATE_PRESSURE`); a move that meets it costs one more PP.
        AbilityId::PRESSURE => AbilityBehavior {
            switch_in: Some(pressure::switch_in),
            announces: Some(crate::state::SwitchInAnnouncement::Pressure),
            pressure: true,
            ..AbilityBehavior::default()
        },
        AbilityId::NEUTRALIZING_GAS => AbilityBehavior {
            switch_in: Some(neutralizing_gas::switch_in),
            switch_in_priority: 2,
            neutralizing_gas: true,
            ..AbilityBehavior::default()
        },
        // As One: Unnerve, plus Chilling Neigh's / Grim Neigh's boost on a knockout.
        AbilityId::AS_ONE_GLASTRIER => AbilityBehavior {
            switch_in: Some(unnerve::as_one),
            switch_in_priority: 1,
            unnerve: true,
            source_after_faint: Some(faint_boosts::moxie),
            ..AbilityBehavior::default()
        },
        AbilityId::AS_ONE_SPECTRIER => AbilityBehavior {
            switch_in: Some(unnerve::as_one),
            switch_in_priority: 1,
            unnerve: true,
            source_after_faint: Some(faint_boosts::grim_neigh),
            ..AbilityBehavior::default()
        },
        AbilityId::BEAST_BOOST => AbilityBehavior {
            source_after_faint: Some(faint_boosts::beast_boost),
            ..AbilityBehavior::default()
        },
        AbilityId::SOUL_HEART => AbilityBehavior {
            any_faint: Some(faint_boosts::soul_heart),
            ..AbilityBehavior::default()
        },
        AbilityId::JUSTIFIED => unordered_reaction(hit_boosts::justified),
        AbilityId::RATTLED => AbilityBehavior {
            after_boost: Some(hit_boosts::rattled_after_boost),
            ..unordered_reaction(hit_boosts::rattled)
        },
        AbilityId::STAMINA => unordered_reaction(hit_boosts::stamina),
        AbilityId::STEAM_ENGINE => unordered_reaction(hit_boosts::steam_engine),
        AbilityId::WATER_COMPACTION => unordered_reaction(hit_boosts::water_compaction),
        AbilityId::WEAK_ARMOR => unordered_reaction(hit_boosts::weak_armor),
        AbilityId::MOTOR_DRIVE => AbilityBehavior {
            try_hit: Some(hit_boosts::motor_drive),
            absorb_reaction: Some(hit_boosts::motor_drive_absorb),
            ..AbilityBehavior::default()
        },
        AbilityId::WELL_BAKED_BODY => AbilityBehavior {
            try_hit: Some(hit_boosts::well_baked_body),
            absorb_reaction: Some(hit_boosts::well_baked_body_absorb),
            ..AbilityBehavior::default()
        },
        AbilityId::EARTH_EATER => AbilityBehavior {
            try_hit: Some(hit_boosts::earth_eater),
            absorb_reaction: Some(absorb::heal_quarter),
            ..AbilityBehavior::default()
        },
        AbilityId::EMERGENCY_EXIT | AbilityId::WIMP_OUT => AbilityBehavior {
            emergency_exit: true,
            ..AbilityBehavior::default()
        },
        AbilityId::MERCILESS => AbilityBehavior {
            crit_against_poisoned: true,
            ..AbilityBehavior::default()
        },
        // Gen 3-4 declare no callback: no battle effect.
        AbilityId::STENCH => AbilityBehavior {
            move_edit: Some(MoveEdit {
                flinch_chance: Some(10),
                ..MoveEdit::default()
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::HEALER => AbilityBehavior {
            residual: Some(ResidualParticipant {
                kind: crate::rules::ResidualKind::Healer,
                handler: veils::healer as ResidualHandler,
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::COMATOSE => AbilityBehavior {
            switch_in: Some(entry_effects::announce),
            try_set_status: Some(veils::comatose),
            counts_as_asleep: true,
            ..AbilityBehavior::default()
        },
        AbilityId::PURIFYING_SALT => AbilityBehavior {
            try_set_status: Some(veils::purifying_salt),
            blocks_volatiles: &[crate::state::VolatileConditionKind::Yawn],
            // Ghost moves at half the attacking stat (`onSourceModifyAtk` 6 / `SpA` 5).
            foe_offense: Some(AbilityBoost {
                when: BoostWhen::MoveType(crate::dex::PokemonType::Ghost),
                modifier: BoostModifier::Fixed(2048),
                priority: 6,
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::LEAF_GUARD => AbilityBehavior {
            try_set_status: Some(veils::leaf_guard),
            volatile_guard: Some(VolatileGuard {
                kinds: &[crate::state::VolatileConditionKind::Yawn],
                allies: false,
                when: VolatileGuardWhen::Sun,
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::SWEET_VEIL => AbilityBehavior {
            ally_try_set_status: Some(veils::sweet_veil),
            volatile_guard: Some(VolatileGuard {
                kinds: &[crate::state::VolatileConditionKind::Yawn],
                allies: true,
                when: VolatileGuardWhen::Always,
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::FLOWER_VEIL => AbilityBehavior {
            ally_try_set_status: Some(veils::flower_veil_status),
            ally_try_stat_change: Some(veils::flower_veil_drops),
            volatile_guard: Some(VolatileGuard {
                kinds: &[crate::state::VolatileConditionKind::Yawn],
                allies: true,
                when: VolatileGuardWhen::GrassType,
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::AROMA_VEIL => AbilityBehavior {
            volatile_guard: Some(VolatileGuard {
                kinds: &[
                    crate::state::VolatileConditionKind::Attract,
                    crate::state::VolatileConditionKind::Disable,
                    crate::state::VolatileConditionKind::Encore,
                    crate::state::VolatileConditionKind::HealBlock,
                    crate::state::VolatileConditionKind::Taunt,
                    crate::state::VolatileConditionKind::Torment,
                ],
                allies: true,
                when: VolatileGuardWhen::Always,
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::NATURAL_CURE => AbilityBehavior {
            switch_out: Some(natural_cure::switch_out),
            ..AbilityBehavior::default()
        },
        AbilityId::REGENERATOR => AbilityBehavior {
            switch_out: Some(regenerator::switch_out),
            ..AbilityBehavior::default()
        },
        AbilityId::ANGER_POINT => AbilityBehavior {
            on_hit: Some(hit_boosts::anger_point),
            after_sub_damage: Some(hit_boosts::anger_point_substitute),
            ..AbilityBehavior::default()
        },
        AbilityId::FLASH_FIRE => AbilityBehavior {
            try_hit: Some(flash_fire::flash_fire),
            absorb_reaction: Some(flash_fire::flash_fire_absorb),
            ends_volatile: Some(crate::state::VolatileConditionKind::FlashFire),
            ..AbilityBehavior::default()
        },
        AbilityId::GUARD_DOG => AbilityBehavior {
            blocks_drag_out: true,
            try_boost_first: Some(hit_boosts::guard_dog),
            ..AbilityBehavior::default()
        },
        AbilityId::BULLETPROOF => AbilityBehavior {
            try_hit: Some(move_guards::bulletproof),
            ..AbilityBehavior::default()
        },
        AbilityId::SOUNDPROOF => AbilityBehavior {
            try_hit: Some(move_guards::soundproof),
            ally_try_hit_side: Some(move_guards::soundproof_side),
            ..AbilityBehavior::default()
        },
        AbilityId::WONDER_GUARD => AbilityBehavior {
            try_hit: Some(move_guards::wonder_guard),
            ..AbilityBehavior::default()
        },
        AbilityId::DAZZLING | AbilityId::QUEENLY_MAJESTY | AbilityId::ARMOR_TAIL => {
            AbilityBehavior {
                blocks_priority_moves: true,
                ..AbilityBehavior::default()
            }
        }
        AbilityId::ANTICIPATION => AbilityBehavior {
            switch_in: Some(move_guards::anticipation),
            announces: Some(crate::state::SwitchInAnnouncement::Anticipation),
            ..AbilityBehavior::default()
        },
        AbilityId::FOREWARN => AbilityBehavior {
            switch_in: Some(move_guards::forewarn),
            announces: Some(crate::state::SwitchInAnnouncement::Forewarn),
            ..AbilityBehavior::default()
        },
        AbilityId::FRISK => AbilityBehavior {
            switch_in: Some(frisk::switch_in),
            announces: Some(crate::state::SwitchInAnnouncement::Frisk),
            ..AbilityBehavior::default()
        },
        AbilityId::STICKY_HOLD => AbilityBehavior {
            sticky_hold: true,
            ..AbilityBehavior::default()
        },
        // Gen 4's Multitype refuses both: its holder's item is never taken, and its ability is
        // never changed (`onTakeItem: false`, `onSetAbility: false`; the second is the callback
        // this family added, DESIGN.md §43.4).
        AbilityId::MULTITYPE => AbilityBehavior {
            keeps_item: true,
            refuses_ability_change: true,
            ..AbilityBehavior::default()
        },
        AbilityId::MAGICIAN => AbilityBehavior {
            magician: true,
            ..AbilityBehavior::default()
        },
        AbilityId::SYMBIOSIS => AbilityBehavior {
            symbiosis: true,
            ..AbilityBehavior::default()
        },
        AbilityId::PICKPOCKET => AbilityBehavior {
            pickpocket: true,
            ..AbilityBehavior::default()
        },
        AbilityId::UNBURDEN => AbilityBehavior {
            unburden: true,
            ..AbilityBehavior::default()
        },
        AbilityId::KLUTZ => AbilityBehavior {
            suppresses_own_item: true,
            ..AbilityBehavior::default()
        },
        AbilityId::LIQUID_OOZE => AbilityBehavior {
            source_try_heal: Some(liquid_ooze::liquid_ooze),
            ..AbilityBehavior::default()
        },
        AbilityId::SUCTION_CUPS => AbilityBehavior {
            blocks_drag_out: true,
            ..AbilityBehavior::default()
        },
        AbilityId::SPEED_BOOST => AbilityBehavior {
            residual: Some(ResidualParticipant {
                kind: crate::rules::ResidualKind::SpeedBoost,
                handler: speed_boost::residual as ResidualHandler,
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::SERENE_GRACE => AbilityBehavior {
            secondary_chance_multiplier: Some(2),
            ..AbilityBehavior::default()
        },
        AbilityId::INFILTRATOR => AbilityBehavior {
            infiltrates: true,
            ..AbilityBehavior::default()
        },
        AbilityId::ELECTRIC_SURGE => AbilityBehavior {
            switch_in: Some(terrain::electric_surge),
            ..AbilityBehavior::default()
        },
        AbilityId::GRASSY_SURGE => AbilityBehavior {
            switch_in: Some(terrain::grassy_surge),
            ..AbilityBehavior::default()
        },
        AbilityId::MISTY_SURGE => AbilityBehavior {
            switch_in: Some(terrain::misty_surge),
            ..AbilityBehavior::default()
        },
        AbilityId::PSYCHIC_SURGE => AbilityBehavior {
            switch_in: Some(terrain::psychic_surge),
            ..AbilityBehavior::default()
        },
        AbilityId::HADRON_ENGINE => AbilityBehavior {
            switch_in: Some(terrain::hadron_engine),
            offense_boost: Some(OffenseBoost {
                stats: OffenseStats::SpecialAttack,
                boost: AbilityBoost {
                    when: BoostWhen::Terrain(crate::state::TerrainKind::Electric),
                    modifier: BoostModifier::Fixed(5461),
                    priority: 5,
                },
            }),
            ..AbilityBehavior::default()
        },
        // Showdown gives `onDamagingHit` no order: after every ordered reaction.
        AbilityId::SEED_SOWER => AbilityBehavior {
            damaging_hit_reaction: Some(OrderedHandler::new(
                i16::MAX,
                terrain::seed_sower as DamagingHitReactionHandler,
            )),
            ..AbilityBehavior::default()
        },
        AbilityId::QUARK_DRIVE => AbilityBehavior {
            switch_in: Some(terrain::quark_drive),
            switch_in_priority: -2,
            quark_drive: true,
            ..AbilityBehavior::default()
        },
        AbilityId::SURGE_SURFER => AbilityBehavior {
            speed_boost: Some(SpeedBoost {
                when: SpeedWhen::Terrain(crate::state::TerrainKind::Electric),
                modifier: 8192,
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::GRASS_PELT => AbilityBehavior {
            defense_boost: Some(AbilityBoost {
                when: BoostWhen::Terrain(crate::state::TerrainKind::Grassy),
                modifier: BoostModifier::Fixed(6144),
                priority: 6,
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::POWER_SPOT => AbilityBehavior {
            ally_base_power: Some(OrderedHandler::new(
                22,
                ally_boost::power_spot as BasePowerChainHandler,
            )),
            ..AbilityBehavior::default()
        },
        AbilityId::BATTERY => AbilityBehavior {
            ally_base_power: Some(OrderedHandler::new(
                22,
                ally_boost::battery as BasePowerChainHandler,
            )),
            ..AbilityBehavior::default()
        },
        AbilityId::STEELY_SPIRIT => AbilityBehavior {
            team_base_power: Some(AbilityBoost {
                when: BoostWhen::MoveType(crate::dex::PokemonType::Steel),
                modifier: BoostModifier::Fixed(6144),
                priority: 22,
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::DARK_AURA => AbilityBehavior {
            switch_in: Some(entry_effects::announce_unless_suppressed),
            aura: Some(crate::dex::PokemonType::Dark),
            ..AbilityBehavior::default()
        },
        AbilityId::FAIRY_AURA => AbilityBehavior {
            switch_in: Some(entry_effects::announce_unless_suppressed),
            aura: Some(crate::dex::PokemonType::Fairy),
            ..AbilityBehavior::default()
        },
        AbilityId::AURA_BREAK => AbilityBehavior {
            switch_in: Some(entry_effects::announce),
            aura_break: true,
            ..AbilityBehavior::default()
        },
        AbilityId::TABLETS_OF_RUIN => ruin(crate::state::Stat::Attack),
        AbilityId::SWORD_OF_RUIN => ruin(crate::state::Stat::Defense),
        AbilityId::VESSEL_OF_RUIN => ruin(crate::state::Stat::SpecialAttack),
        AbilityId::BEADS_OF_RUIN => ruin(crate::state::Stat::SpecialDefense),
        AbilityId::KEEN_EYE => AbilityBehavior {
            try_stat_change: Some(drop_guard::keen_eye),
            move_edit: Some(MoveEdit {
                ignore_evasion: true,
                ..MoveEdit::default()
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::ILLUMINATE => AbilityBehavior {
            try_stat_change: Some(drop_guard::illuminate),
            move_edit: Some(MoveEdit {
                ignore_evasion: true,
                ..MoveEdit::default()
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::MINDS_EYE => AbilityBehavior {
            try_stat_change: Some(drop_guard::minds_eye),
            move_edit: Some(MoveEdit {
                ignore_evasion: true,
                normal_fighting_ignore_immunity: true,
                ..MoveEdit::default()
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::SCRAPPY => AbilityBehavior {
            try_stat_change: Some(drop_guard::scrappy),
            move_edit: Some(MoveEdit {
                normal_fighting_ignore_immunity: true,
                ..MoveEdit::default()
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::LONG_REACH => move_edit(MoveEdit {
            no_contact: true,
            ..MoveEdit::default()
        }),
        AbilityId::PROPELLER_TAIL | AbilityId::STALWART => move_edit(MoveEdit {
            tracks_target: true,
            ..MoveEdit::default()
        }),
        AbilityId::UNSEEN_FIST => move_edit(MoveEdit {
            contact_ignores_protect: true,
            ..MoveEdit::default()
        }),
        AbilityId::SKILL_LINK => move_edit(MoveEdit {
            max_hits: true,
            ..MoveEdit::default()
        }),
        AbilityId::HEAVY_METAL => AbilityBehavior {
            weight_modifier: Some(WeightModifier {
                priority: 1,
                factor: crate::rules::Fraction::new(2, 1),
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::LIGHT_METAL => AbilityBehavior {
            weight_modifier: Some(WeightModifier {
                priority: 0,
                factor: crate::rules::Fraction::new(1, 2),
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::ROCK_HEAD => AbilityBehavior {
            blocks_recoil: true,
            ..AbilityBehavior::default()
        },
        AbilityId::UNAWARE => AbilityBehavior {
            unaware: true,
            ..AbilityBehavior::default()
        },
        AbilityId::PLUS => plus_minus(AbilityId::MINUS),
        AbilityId::MINUS => plus_minus(AbilityId::PLUS),
        AbilityId::PARENTAL_BOND => AbilityBehavior {
            parental_bond: true,
            ..AbilityBehavior::default()
        },
        AbilityId::SHEER_FORCE => AbilityBehavior {
            move_edit: Some(MoveEdit {
                sheer_force: true,
                ..MoveEdit::default()
            }),
            base_power_boost: Some(AbilityBoost {
                when: BoostWhen::SheerForce,
                modifier: BoostModifier::Fixed(5325),
                priority: 21,
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::SLOW_START => AbilityBehavior {
            switch_in: Some(slow_start::switch_in),
            residual: Some(ResidualParticipant {
                kind: crate::rules::ResidualKind::SlowStart,
                handler: slow_start::residual as ResidualHandler,
            }),
            offense_boost: Some(OffenseBoost {
                stats: OffenseStats::Both,
                boost: AbilityBoost {
                    when: BoostWhen::SlowStart,
                    modifier: BoostModifier::Fixed(2048),
                    priority: 5,
                },
            }),
            speed_boost: Some(SpeedBoost {
                when: SpeedWhen::SlowStart,
                modifier: 2048,
            }),
            announces: Some(crate::state::SwitchInAnnouncement::SlowStart),
            ..AbilityBehavior::default()
        },
        AbilityId::GORILLA_TACTICS => AbilityBehavior {
            offense_boost: Some(OffenseBoost {
                stats: OffenseStats::Attack,
                boost: AbilityBoost {
                    when: BoostWhen::Always,
                    modifier: BoostModifier::Fixed(6144),
                    priority: 1,
                },
            }),
            choice_lock: true,
            boost_suspended_by_dynamax: true,
            ..AbilityBehavior::default()
        },
        AbilityId::SUPREME_OVERLORD => AbilityBehavior {
            switch_in: Some(supreme_overlord::switch_in),
            base_power_boost: Some(AbilityBoost {
                when: BoostWhen::Always,
                modifier: BoostModifier::FallenAllies,
                priority: 21,
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::STAKEOUT => AbilityBehavior {
            offense_boost: Some(OffenseBoost {
                stats: OffenseStats::Both,
                boost: AbilityBoost {
                    when: BoostWhen::OpponentEnteredThisTurn,
                    modifier: BoostModifier::Fixed(8192),
                    priority: 5,
                },
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::ORICHALCUM_PULSE => AbilityBehavior {
            switch_in: Some(weather::orichalcum_pulse),
            offense_boost: Some(OffenseBoost {
                stats: OffenseStats::Attack,
                boost: AbilityBoost {
                    when: BoostWhen::Weather(crate::state::WeatherKind::Sun),
                    modifier: BoostModifier::Fixed(5461),
                    priority: 5,
                },
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::NEUROFORCE => AbilityBehavior {
            damage_boost: Some(DamageBoost {
                when: DamageBoostWhen::SuperEffective,
                modifier: 5120,
            }),
            ..AbilityBehavior::default()
        },
        AbilityId::FRIEND_GUARD => AbilityBehavior {
            ally_damage_modifier: Some(3072),
            ..AbilityBehavior::default()
        },
        AbilityId::WATER_ABSORB => AbilityBehavior {
            try_hit: Some(absorb::water_absorb),
            absorb_reaction: Some(absorb::heal_quarter),
            ..AbilityBehavior::default()
        },
        AbilityId::VOLT_ABSORB => AbilityBehavior {
            try_hit: Some(absorb::volt_absorb),
            absorb_reaction: Some(absorb::heal_quarter),
            ..AbilityBehavior::default()
        },
        AbilityId::OVERCOAT => AbilityBehavior {
            weather_and_powder_immune: true,
            ..AbilityBehavior::default()
        },
        // Mycelium Might: a status move goes last in its bracket and ignores the breakable
        // abilities of the Pokémon it meets.
        AbilityId::MYCELIUM_MIGHT => AbilityBehavior {
            fractional_priority: Some(crate::effects::FractionalPriority::DelayStatus),
            move_edit: Some(MoveEdit {
                status_ignores_abilities: true,
                ..MoveEdit::default()
            }),
            ..AbilityBehavior::default()
        },
        // Magic Bounce: `onTryHit` (priority 1, after Magic Coat's 2); the reflection itself is
        // the hit gate's (`MovePipeline::reflect_move`).
        AbilityId::MAGIC_BOUNCE => AbilityBehavior {
            magic_bounce: true,
            ..AbilityBehavior::default()
        },
        // Dancer: no callbacks; the Shell's post-move step (DESIGN.md §42.9).
        AbilityId::DANCER => AbilityBehavior {
            dancer: true,
            ..AbilityBehavior::default()
        },
        AbilityId::STALL => AbilityBehavior {
            fractional_priority: Some(crate::effects::FractionalPriority::Delay),
            ..AbilityBehavior::default()
        },
        AbilityId::PRANKSTER => AbilityBehavior {
            modify_priority: Some(crate::effects::PriorityBoost::Prankster),
            ..AbilityBehavior::default()
        },
        AbilityId::GALE_WINGS => AbilityBehavior {
            modify_priority: Some(crate::effects::PriorityBoost::GaleWings),
            ..AbilityBehavior::default()
        },
        AbilityId::TRIAGE => AbilityBehavior {
            modify_priority: Some(crate::effects::PriorityBoost::Triage),
            ..AbilityBehavior::default()
        },
        AbilityId::QUICK_DRAW => AbilityBehavior {
            fractional_priority: Some(crate::effects::FractionalPriority::QuickDraw),
            ..AbilityBehavior::default()
        },
        AbilityId::TELEPATHY => AbilityBehavior {
            try_hit: Some(telepathy::try_hit),
            ..AbilityBehavior::default()
        },
        _ => AbilityBehavior::default(),
    }
}

/// Pickup's `onResidual` (`BattleContext::pickup`).
fn pickup_residual(ctx: &mut BattleContext<'_>, holder: PokemonId) {
    ctx.pickup(holder);
}

/// Chlorophyll, Swift Swim, Sand Rush, Slush Rush: ×2 Speed in their weather.
fn speedy(weather: crate::state::WeatherKind) -> AbilityBehavior {
    AbilityBehavior {
        speed_boost: Some(SpeedBoost {
            when: SpeedWhen::Weather(weather),
            modifier: 8192,
        }),
        ..AbilityBehavior::default()
    }
}

fn strong_weather(kind: crate::state::WeatherKind) -> AbilityBehavior {
    AbilityBehavior {
        strong_weather: Some(kind),
        ..AbilityBehavior::default()
    }
}
