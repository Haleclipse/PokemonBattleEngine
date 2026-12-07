//! Each move's behavior (`definition`): one lookup per move, a table, with the small
//! constructors it is written with.

use super::behavior::{
    AfterHitEffect, Announcement, HitOrSubEffect, HitTrap, ItemGift, ItemTake, MaxMoveEffect,
    MoveBehavior, OwnType, PowerBoost, PowerChance, PowerCondition, PowerFormula, RandomPower,
    SecondaryOnHit, TargetHeal, TargetHealWhen, TargetRule, TryImmunity, TryUse, TypeEffectiveness,
    WeatherAccuracy, WeatherHeal, ZTerrain,
};
use crate::dex::{ChargeSkip, TwoTurnSpec};
use crate::ids::MoveId;
use crate::rules::{DamageBonusStage, Fraction, SemiInvulnerableKind};

/// A Max Move's behavior: its `self.onHit` alone.
fn max_effect(effect: MaxMoveEffect) -> MoveBehavior {
    MoveBehavior {
        max_move_effect: Some(effect),
        ..MoveBehavior::default()
    }
}

/// Every move's data behavior, in every generation; the dex restricts them to what each
/// generation declares (`MoveBehavior::restricted_to`). Most moves need none.
pub fn definition(move_id: MoveId) -> MoveBehavior {
    match move_id {
        MoveId::ACROBATICS => formula(PowerFormula::DoubledWithoutItem),
        MoveId::FALSE_SWIPE | MoveId::HOLD_BACK => MoveBehavior {
            spares_target: true,
            ..MoveBehavior::default()
        },
        MoveId::HIGH_JUMP_KICK | MoveId::JUMP_KICK | MoveId::AXE_KICK | MoveId::SUPERCELL_SLAM => {
            MoveBehavior {
                crash_damage: true,
                ..MoveBehavior::default()
            }
        }
        MoveId::MIND_BLOWN => MoveBehavior {
            self_damage_after_move: Some(Fraction::new(1, 2)),
            stopped_by_damp: true,
            ..MoveBehavior::default()
        },
        MoveId::STEEL_BEAM => MoveBehavior {
            self_damage_after_move: Some(Fraction::new(1, 2)),
            ..MoveBehavior::default()
        },
        MoveId::EXPLOSION | MoveId::SELF_DESTRUCT => MoveBehavior {
            halves_defense: true,
            stopped_by_damp: true,
            ..MoveBehavior::default()
        },
        MoveId::MISTY_EXPLOSION => MoveBehavior {
            power_boost: Some(PowerBoost {
                condition: PowerCondition::GroundedInTerrain(crate::state::TerrainKind::Misty),
                modifier: 6144,
            }),
            stopped_by_damp: true,
            ..MoveBehavior::default()
        },
        MoveId::FINAL_GAMBIT => MoveBehavior {
            damage_override: Some(crate::dex::FixedDamage::UserHp),
            ..MoveBehavior::default()
        },
        MoveId::FLYING_PRESS => MoveBehavior {
            effectiveness: Some(TypeEffectiveness::AlsoAs(crate::dex::PokemonType::Flying)),
            ..MoveBehavior::default()
        },
        MoveId::THOUSAND_ARROWS => MoveBehavior {
            effectiveness: Some(TypeEffectiveness::GroundReachesTheAirborne),
            ..MoveBehavior::default()
        },
        MoveId::FREEZE_DRY => MoveBehavior {
            effectiveness: Some(TypeEffectiveness::SuperEffectiveOn(
                crate::dex::PokemonType::Water,
            )),
            ..MoveBehavior::default()
        },
        MoveId::TOXIC => MoveBehavior {
            sure_hit_user_type: Some(crate::dex::PokemonType::Poison),
            ..MoveBehavior::default()
        },
        MoveId::ERUPTION | MoveId::WATER_SPOUT | MoveId::DRAGON_ENERGY => {
            formula(PowerFormula::UserHpScaled)
        }
        MoveId::FLAIL | MoveId::REVERSAL => formula(PowerFormula::UserHpBands),
        MoveId::ELECTRO_BALL => formula(PowerFormula::SpeedRatioBands),
        MoveId::GYRO_BALL => formula(PowerFormula::InverseSpeedRatio),
        MoveId::STORED_POWER | MoveId::POWER_TRIP => formula(PowerFormula::UserPositiveBoosts),
        MoveId::PUNISHMENT => formula(PowerFormula::TargetPositiveBoosts),
        MoveId::CRUSH_GRIP | MoveId::WRING_OUT => {
            formula(PowerFormula::TargetHpScaled { max: 120 })
        }
        MoveId::HARD_PRESS => formula(PowerFormula::TargetHpScaled { max: 100 }),
        MoveId::HEX | MoveId::INFERNAL_PARADE => formula(PowerFormula::DoubledAgainstStatus),
        MoveId::RISING_VOLTAGE => formula(PowerFormula::DoubledInElectricTerrain),
        MoveId::RETURN => formula(PowerFormula::Happiness),
        MoveId::FRUSTRATION => formula(PowerFormula::Unhappiness),
        MoveId::FEINT => MoveBehavior {
            try_use: Some(TryUse::TargetProtected),
            ..MoveBehavior::default()
        },
        MoveId::ENDEAVOR => MoveBehavior {
            damage_override: Some(crate::dex::FixedDamage::TargetHpMinusUserHp),
            try_use: Some(TryUse::UserHpBelowTarget),
            try_immunity: Some(TryImmunity::UserHpBelowTarget),
            ..MoveBehavior::default()
        },
        MoveId::BURNING_JEALOUSY => MoveBehavior {
            secondary_on_hit: Some(SecondaryOnHit {
                effect: crate::dex::SecondaryEffect::Status(crate::state::NonVolatileStatus::Burn),
                requires: Some(crate::dex::SecondaryRequirement::TargetStatsRaisedThisTurn),
            }),
            ..MoveBehavior::default()
        },
        MoveId::ALLURING_VOICE => MoveBehavior {
            secondary_on_hit: Some(SecondaryOnHit {
                effect: crate::dex::SecondaryEffect::Volatile(
                    crate::state::VolatileConditionKind::Confusion,
                ),
                requires: Some(crate::dex::SecondaryRequirement::TargetStatsRaisedThisTurn),
            }),
            ..MoveBehavior::default()
        },
        MoveId::WEATHER_BALL => MoveBehavior {
            own_type: Some(OwnType::Weather),
            ..MoveBehavior::default()
        },
        MoveId::REVELATION_DANCE => MoveBehavior {
            own_type: Some(OwnType::UserFirstType),
            ..MoveBehavior::default()
        },
        MoveId::HIDDEN_POWER => MoveBehavior {
            own_type: Some(OwnType::HiddenPower),
            power_formula: Some(PowerFormula::HiddenPower),
            ..MoveBehavior::default()
        },
        MoveId::BEAT_UP => MoveBehavior {
            beat_up: true,
            power_formula: Some(PowerFormula::BeatUp),
            ..MoveBehavior::default()
        },
        MoveId::PHOTON_GEYSER => MoveBehavior {
            category_by_stats: true,
            ..MoveBehavior::default()
        },
        // Ultra Necrozma's own Z-Move (DESIGN.md §44.4): its `onModifyMove` is Photon Geyser's
        // (the higher of Attack and Special Attack decides), and its data ignores the target's
        // ability.
        MoveId::LIGHT_THAT_BURNS_THE_SKY => MoveBehavior {
            category_by_stats: true,
            ..MoveBehavior::default()
        },
        MoveId::TERA_BLAST => MoveBehavior {
            tera_blast: true,
            ..MoveBehavior::default()
        },
        MoveId::TERA_STARSTORM => MoveBehavior {
            tera_starstorm: true,
            ..MoveBehavior::default()
        },
        MoveId::SHELL_SIDE_ARM => MoveBehavior {
            category_by_estimate: true,
            announcement: Some(Announcement::Category),
            ..MoveBehavior::default()
        },
        MoveId::PRESENT => MoveBehavior {
            random_power: Some(RandomPower::Present),
            type_index_damage: true,
            ..MoveBehavior::default()
        },
        MoveId::POLLEN_PUFF => MoveBehavior {
            ally_heal: Some(Fraction::new(1, 2)),
            ..MoveBehavior::default()
        },
        MoveId::ECHOED_VOICE => MoveBehavior {
            echoes: true,
            power_formula: Some(PowerFormula::Echoed),
            ..MoveBehavior::default()
        },
        MoveId::ROUND => MoveBehavior {
            prioritizes_same_move: true,
            power_formula: Some(PowerFormula::DoubledWhenPrioritized),
            ..MoveBehavior::default()
        },
        MoveId::DARK_VOID => MoveBehavior {
            try_use: Some(TryUse::UserSpecies(crate::ids::SpeciesId::DARKRAI)),
            ..MoveBehavior::default()
        },
        // Hyperspace Fury: Hoopa-Unbound only (`-fail`; Hoopa itself is told `[forme]`).
        MoveId::HYPERSPACE_FURY => MoveBehavior {
            try_use: Some(TryUse::UserSpecies(crate::ids::SpeciesId::HOOPA_UNBOUND)),
            ..MoveBehavior::default()
        },
        // Aura Wheel: Morpeko's own move, Dark in its Hangry forme, Electric otherwise.
        MoveId::AURA_WHEEL => MoveBehavior {
            try_use: Some(TryUse::UserSpeciesFamily(crate::ids::SpeciesId::MORPEKO)),
            own_type: Some(OwnType::UserSpecies(&[(
                crate::ids::SpeciesId::MORPEKO_HANGRY,
                crate::dex::PokemonType::Dark,
            )])),
            ..MoveBehavior::default()
        },
        // Ivy Cudgel: the type of the Ogerpon forme that holds it (its Terastal formes too);
        // its Masks are separate items (`effects::items`).
        MoveId::JUDGMENT => MoveBehavior {
            own_type: Some(OwnType::HeldItemType(ItemGift::Plate)),
            ..MoveBehavior::default()
        },
        // Multi-Attack: the type of the Memory the user holds (`onModifyType`'s Memory event;
        // Normal without one — a Z-Crystal has no `onMemory`). Techno Blast is the same with a
        // Drive (`onDrive`).
        MoveId::MULTI_ATTACK => MoveBehavior {
            own_type: Some(OwnType::HeldItemType(ItemGift::Memory)),
            ..MoveBehavior::default()
        },
        MoveId::TECHNO_BLAST => MoveBehavior {
            own_type: Some(OwnType::HeldItemType(ItemGift::Drive)),
            ..MoveBehavior::default()
        },
        MoveId::IVY_CUDGEL => MoveBehavior {
            type_animation: Some(true),
            own_type: Some(OwnType::UserSpecies(&[
                (
                    crate::ids::SpeciesId::OGERPON_WELLSPRING,
                    crate::dex::PokemonType::Water,
                ),
                (
                    crate::ids::SpeciesId::OGERPON_WELLSPRING_TERA,
                    crate::dex::PokemonType::Water,
                ),
                (
                    crate::ids::SpeciesId::OGERPON_HEARTHFLAME,
                    crate::dex::PokemonType::Fire,
                ),
                (
                    crate::ids::SpeciesId::OGERPON_HEARTHFLAME_TERA,
                    crate::dex::PokemonType::Fire,
                ),
                (
                    crate::ids::SpeciesId::OGERPON_CORNERSTONE,
                    crate::dex::PokemonType::Rock,
                ),
                (
                    crate::ids::SpeciesId::OGERPON_CORNERSTONE_TERA,
                    crate::dex::PokemonType::Rock,
                ),
            ])),
            ..MoveBehavior::default()
        },
        MoveId::POLTERGEIST => MoveBehavior {
            try_use: Some(TryUse::TargetHoldsItem),
            announcement: Some(Announcement::TargetItem),
            ..MoveBehavior::default()
        },
        MoveId::PAY_DAY => MoveBehavior {
            announcement: Some(Announcement::Coins),
            ..MoveBehavior::default()
        },
        MoveId::FICKLE_BEAM => MoveBehavior {
            power_chance: Some(PowerChance {
                numerator: 3,
                denominator: 10,
                modifier: 8192,
            }),
            ..MoveBehavior::default()
        },
        MoveId::MAGNITUDE => MoveBehavior {
            random_power: Some(RandomPower::Magnitude),
            ..MoveBehavior::default()
        },
        MoveId::PSYWAVE => MoveBehavior {
            damage_override: Some(crate::dex::FixedDamage::Psywave),
            ..MoveBehavior::default()
        },
        MoveId::TRIPLE_KICK => formula(PowerFormula::PerHit(10)),
        MoveId::TRIPLE_AXEL => formula(PowerFormula::PerHit(20)),
        MoveId::TRI_ATTACK => MoveBehavior {
            secondary_on_hit: Some(SecondaryOnHit {
                effect: crate::dex::SecondaryEffect::RandomStatus([
                    crate::state::NonVolatileStatus::Burn,
                    crate::state::NonVolatileStatus::Paralysis,
                    crate::state::NonVolatileStatus::Freeze,
                ]),
                requires: None,
            }),
            status_pick_before_chance: true,
            ..MoveBehavior::default()
        },
        MoveId::DIRE_CLAW => MoveBehavior {
            secondary_on_hit: Some(SecondaryOnHit {
                effect: crate::dex::SecondaryEffect::RandomStatus([
                    crate::state::NonVolatileStatus::Poison,
                    crate::state::NonVolatileStatus::Paralysis,
                    crate::state::NonVolatileStatus::Sleep,
                ]),
                requires: None,
            }),
            ..MoveBehavior::default()
        },
        MoveId::CHATTER => MoveBehavior {
            secondaries_need_user_species: Some(crate::ids::SpeciesId::CHATOT),
            ..MoveBehavior::default()
        },
        MoveId::RELIC_SONG => MoveBehavior {
            forme_toggle: Some((
                crate::ids::SpeciesId::MELOETTA,
                crate::ids::SpeciesId::MELOETTA_PIROUETTE,
            )),
            ..MoveBehavior::default()
        },
        MoveId::ORDER_UP => MoveBehavior {
            order_up: true,
            ..MoveBehavior::default()
        },
        MoveId::FELL_STINGER => MoveBehavior {
            knock_out_boost: Some(crate::state::Stat::Attack),
            ..MoveBehavior::default()
        },
        MoveId::DREAM_EATER => MoveBehavior {
            try_immunity: Some(TryImmunity::TargetAsleep),
            ..MoveBehavior::default()
        },
        MoveId::SYNCHRONOISE => MoveBehavior {
            try_immunity: Some(TryImmunity::SharesUserType),
            ..MoveBehavior::default()
        },
        MoveId::ATTRACT | MoveId::CAPTIVATE => MoveBehavior {
            try_immunity: Some(TryImmunity::OppositeGender),
            ..MoveBehavior::default()
        },
        MoveId::KNOCK_OFF => MoveBehavior {
            power_boost: Some(PowerBoost {
                condition: PowerCondition::TargetItemTakable(MoveId::KNOCK_OFF),
                modifier: 6144,
            }),
            takes_item: Some(ItemTake::KnockOff),
            ..MoveBehavior::default()
        },
        // Gen 2 Thief's 100 % secondary `onHit`; Gen 3+ Thief and Covet's `onAfterHit`.
        MoveId::THIEF => MoveBehavior {
            secondary_on_hit: Some(SecondaryOnHit {
                effect: crate::dex::SecondaryEffect::StealItem,
                requires: None,
            }),
            takes_item: Some(ItemTake::Steal),
            ..MoveBehavior::default()
        },
        MoveId::TRICK | MoveId::SWITCHEROO => MoveBehavior {
            try_immunity: Some(TryImmunity::NoStickyHold),
            ..MoveBehavior::default()
        },
        MoveId::WORRY_SEED => MoveBehavior {
            try_immunity: Some(TryImmunity::NotTruantOrInsomnia),
            ..MoveBehavior::default()
        },
        MoveId::LEECH_SEED => MoveBehavior {
            try_immunity: Some(TryImmunity::NotGrass),
            ..MoveBehavior::default()
        },
        MoveId::INCINERATE => MoveBehavior {
            burns_item: true,
            ..MoveBehavior::default()
        },
        MoveId::BUG_BITE | MoveId::PLUCK => MoveBehavior {
            steals_berry: true,
            ..MoveBehavior::default()
        },
        MoveId::FLING => MoveBehavior {
            fling: true,
            ..MoveBehavior::default()
        },
        MoveId::NATURAL_GIFT => MoveBehavior {
            own_type: Some(OwnType::NaturalGift),
            natural_gift: true,
            ..MoveBehavior::default()
        },
        // Belch's `onTry` repeats its `onDisableMove` for a call from outside the request;
        // nothing calls it (no `metronome` flag, and Sleep Talk, Assist, Copycat, Me First,
        // Mimic and Instruct refuse it), so the request is where it is refused.
        MoveId::BELCH => MoveBehavior {
            try_use: Some(TryUse::UserAteBerry),
            self_disables: true,
            ..MoveBehavior::default()
        },
        // Snore's `onTry` (its `sleepUsable` lets it past the sleeping user's BeforeMove,
        // `MoveFlags::sleep_usable`).
        // Sleep Talk's `onTry` (its `sleepUsable` lets it past the sleeping user's BeforeMove);
        // Gen 4's `onTryHit` under a Choice lock or an Encore is its `tries`.
        MoveId::SLEEP_TALK => MoveBehavior {
            try_use: Some(TryUse::UserAsleep),
            ..MoveBehavior::default()
        },
        MoveId::SNORE => MoveBehavior {
            try_use: Some(TryUse::UserAsleep),
            ..MoveBehavior::default()
        },
        MoveId::STUFF_CHEEKS => MoveBehavior {
            try_use: Some(TryUse::UserHoldsBerry),
            self_disables: true,
            ..MoveBehavior::default()
        },
        MoveId::COVET => MoveBehavior {
            takes_item: Some(ItemTake::Steal),
            ..MoveBehavior::default()
        },
        MoveId::YAWN => MoveBehavior {
            target_rule: Some(TargetRule::TargetUnstatused),
            ..MoveBehavior::default()
        },
        // Gen 2 only declares the `onTryHit` (the component is off elsewhere).
        MoveId::ROAR | MoveId::WHIRLWIND => MoveBehavior {
            target_rule: Some(TargetRule::UserMovesLast),
            ..MoveBehavior::default()
        },
        MoveId::EMBARGO => MoveBehavior {
            target_rule: Some(TargetRule::ItemBoundTarget),
            ..MoveBehavior::default()
        },
        MoveId::GASTRO_ACID => MoveBehavior {
            target_rule: Some(TargetRule::SuppressibleAbility),
            ..MoveBehavior::default()
        },
        MoveId::PSYCHO_SHIFT => MoveBehavior {
            status_transfer: true,
            ..MoveBehavior::default()
        },
        MoveId::PURIFY => MoveBehavior {
            cure_target: Some(Fraction::new(1, 2)),
            ..MoveBehavior::default()
        },
        MoveId::PSYCHIC_NOISE => MoveBehavior {
            heal_block_turns: Some(2),
            ..MoveBehavior::default()
        },
        MoveId::THROAT_CHOP => MoveBehavior {
            secondary_on_hit: Some(SecondaryOnHit {
                effect: crate::dex::SecondaryEffect::Volatile(
                    crate::state::VolatileConditionKind::ThroatChop,
                ),
                requires: None,
            }),
            ..MoveBehavior::default()
        },
        MoveId::SPARKLING_ARIA => MoveBehavior {
            cures_burn_after_move: true,
            ..MoveBehavior::default()
        },
        MoveId::SWAGGER => MoveBehavior {
            misses_maxed_attack: true,
            boosts_through_gen2_substitute: true,
            ..MoveBehavior::default()
        },
        MoveId::MEAN_LOOK | MoveId::SPIDER_WEB => MoveBehavior {
            through_gen2_substitute: true,
            ..MoveBehavior::default()
        },
        MoveId::TRUMP_CARD => MoveBehavior {
            power_formula: Some(PowerFormula::PpLeftBands),
            no_pp_boosts: true,
            ..MoveBehavior::default()
        },
        MoveId::WATER_SHURIKEN => formula(PowerFormula::AshGreninjaBonus),
        MoveId::WAKE_UP_SLAP => MoveBehavior {
            power_formula: Some(PowerFormula::DoubledAgainst(
                crate::state::NonVolatileStatus::Sleep,
            )),
            cures_target_status: Some(crate::state::NonVolatileStatus::Sleep),
            ..MoveBehavior::default()
        },
        MoveId::SMELLING_SALTS => MoveBehavior {
            power_formula: Some(PowerFormula::DoubledAgainst(
                crate::state::NonVolatileStatus::Paralysis,
            )),
            cures_target_status: Some(crate::state::NonVolatileStatus::Paralysis),
            ..MoveBehavior::default()
        },
        MoveId::LOW_KICK | MoveId::GRASS_KNOT => MoveBehavior {
            power_formula: Some(PowerFormula::TargetWeightBands),
            dynamax_only_try_hit: true,
            ..MoveBehavior::default()
        },
        MoveId::HEAVY_SLAM | MoveId::HEAT_CRASH => MoveBehavior {
            power_formula: Some(PowerFormula::WeightRatioBands),
            dynamax_only_try_hit: true,
            ..MoveBehavior::default()
        },
        MoveId::FACADE => MoveBehavior {
            power_boost: Some(PowerBoost {
                condition: PowerCondition::UserStatusedAwake,
                modifier: 8192,
            }),
            ignores_burn_drop: true,
            ..MoveBehavior::default()
        },
        MoveId::CHLOROBLAST => MoveBehavior {
            max_hp_recoil: Some(Fraction::new(1, 2)),
            ..MoveBehavior::default()
        },
        MoveId::STRUGGLE => MoveBehavior {
            typeless: true,
            ..MoveBehavior::default()
        },
        MoveId::HYDRO_STEAM => MoveBehavior {
            sun_boosted: true,
            ..MoveBehavior::default()
        },
        MoveId::BRINE => boost(PowerCondition::TargetAtHalfHp, 8192),
        MoveId::VENOSHOCK | MoveId::BARB_BARRAGE => boost(PowerCondition::TargetPoisoned, 8192),
        MoveId::COLLISION_COURSE | MoveId::ELECTRO_DRIFT => {
            boost(PowerCondition::SuperEffective, 5461)
        }
        MoveId::PSYBLADE => boost(PowerCondition::ElectricTerrain, 6144),
        MoveId::PAYBACK => formula(PowerFormula::DoubledIfTargetMoved),
        MoveId::BOLT_BEAK | MoveId::FISHIOUS_REND => {
            formula(PowerFormula::DoubledIfTargetYetToMove)
        }
        MoveId::REVENGE | MoveId::AVALANCHE => formula(PowerFormula::DoubledIfDamagedByTarget),
        MoveId::ASSURANCE => formula(PowerFormula::DoubledIfTargetHurt),
        MoveId::STOMPING_TANTRUM | MoveId::TEMPER_FLARE => {
            formula(PowerFormula::DoubledAfterFailure)
        }
        MoveId::RAGE_FIST => formula(PowerFormula::TimesAttacked),
        MoveId::LAST_RESPECTS => formula(PowerFormula::FaintedAllies),
        MoveId::RETALIATE => boost(PowerCondition::AllyFaintedLastTurn, 8192),
        MoveId::LASH_OUT => boost(PowerCondition::UserStatsLoweredThisTurn, 8192),
        MoveId::FUSION_FLARE => boost(PowerCondition::AfterMove(MoveId::FUSION_BOLT), 8192),
        MoveId::FUSION_BOLT => boost(PowerCondition::AfterMove(MoveId::FUSION_FLARE), 8192),
        MoveId::THUNDER | MoveId::HURRICANE => accuracy(WeatherAccuracy::RainSureSunHalf),
        MoveId::BLEAKWIND_STORM | MoveId::WILDBOLT_STORM | MoveId::SANDSEAR_STORM => {
            accuracy(WeatherAccuracy::RainSure)
        }
        MoveId::BLIZZARD => accuracy(WeatherAccuracy::SnowSure),
        MoveId::GROWTH => MoveBehavior {
            sun_doubles_boosts: true,
            ..MoveBehavior::default()
        },
        MoveId::SPIT_UP => MoveBehavior {
            power_formula: Some(PowerFormula::StockpileLayers),
            try_use: Some(TryUse::Stockpiled),
            ends_stockpile: true,
            ..MoveBehavior::default()
        },
        MoveId::CLEAR_SMOG => MoveBehavior {
            clears_target_stages: true,
            ..MoveBehavior::default()
        },
        MoveId::HEAL_PULSE => MoveBehavior {
            target_heal: Some(TargetHeal {
                more_when: TargetHealWhen::UserAbility(crate::ids::AbilityId::MEGA_LAUNCHER),
                modifier: 3072,
            }),
            ..MoveBehavior::default()
        },
        MoveId::FLORAL_HEALING => MoveBehavior {
            target_heal: Some(TargetHeal {
                more_when: TargetHealWhen::Terrain(crate::state::TerrainKind::Grassy),
                modifier: 2732,
            }),
            ..MoveBehavior::default()
        },
        MoveId::BURN_UP => MoveBehavior {
            burns_up: Some(crate::dex::PokemonType::Fire),
            ..MoveBehavior::default()
        },
        MoveId::DOUBLE_SHOCK => MoveBehavior {
            burns_up: Some(crate::dex::PokemonType::Electric),
            ..MoveBehavior::default()
        },
        MoveId::RECOVER | MoveId::SOFT_BOILED => MoveBehavior {
            on_hit_heal: Some(Fraction::new(1, 2)),
            ..MoveBehavior::default()
        },
        MoveId::MOONLIGHT | MoveId::MORNING_SUN | MoveId::SYNTHESIS => MoveBehavior {
            weather_heal: Some(WeatherHeal::Sunlight),
            ..MoveBehavior::default()
        },
        MoveId::SHORE_UP => MoveBehavior {
            weather_heal: Some(WeatherHeal::Sand),
            ..MoveBehavior::default()
        },
        MoveId::SUPER_FANG | MoveId::RUINATION | MoveId::NATURES_MADNESS => MoveBehavior {
            damage_override: Some(crate::dex::FixedDamage::HalfTargetHp),
            ..MoveBehavior::default()
        },
        MoveId::SUCKER_PUNCH | MoveId::THUNDERCLAP => MoveBehavior {
            try_use: Some(TryUse::TargetAttacksNext),
            ..MoveBehavior::default()
        },
        MoveId::ROLLOUT | MoveId::ICE_BALL => MoveBehavior {
            rolling: true,
            ..formula(PowerFormula::Rolling)
        },
        MoveId::PURSUIT => MoveBehavior {
            marks_pursuit: true,
            sure_hit_on_switching: true,
            ..formula(PowerFormula::DoubledAgainstSwitching)
        },
        MoveId::UPPER_HAND => MoveBehavior {
            try_use: Some(TryUse::TargetUsesPriorityMove),
            ..MoveBehavior::default()
        },
        MoveId::COUNTER => MoveBehavior {
            turn_start_volatile: Some(crate::state::VolatileConditionKind::Counter),
            ..retaliation(crate::dex::Retaliation::Counter)
        },
        MoveId::MIRROR_COAT => MoveBehavior {
            turn_start_volatile: Some(crate::state::VolatileConditionKind::MirrorCoat),
            ..retaliation(crate::dex::Retaliation::MirrorCoat)
        },
        MoveId::METAL_BURST | MoveId::COMEUPPANCE => {
            retaliation(crate::dex::Retaliation::MetalBurst)
        }
        MoveId::FURY_CUTTER => formula(PowerFormula::FuryCutter),
        MoveId::LAST_RESORT => MoveBehavior {
            try_use: Some(TryUse::OtherMovesUsed),
            ..MoveBehavior::default()
        },
        MoveId::FAKE_OUT | MoveId::FIRST_IMPRESSION => MoveBehavior {
            try_use: Some(TryUse::FirstAction),
            ..MoveBehavior::default()
        },
        MoveId::FLY => MoveBehavior {
            two_turn: Some(TwoTurnSpec {
                skip: ChargeSkip::Never,
                invulnerable: Some(SemiInvulnerableKind::Flying),
                charge_boost: None,
                bonus_stage: DamageBonusStage::FinalDamage,
            }),
            charge_fails_asleep: true,
            ..MoveBehavior::default()
        },
        MoveId::DIG => MoveBehavior {
            two_turn: Some(TwoTurnSpec {
                skip: ChargeSkip::Never,
                invulnerable: Some(SemiInvulnerableKind::Underground),
                charge_boost: None,
                bonus_stage: DamageBonusStage::FinalDamage,
            }),
            charge_fails_asleep: true,
            ..MoveBehavior::default()
        },
        // Bounce hides in the air like Fly, but its condition doubles Gust / Twister at the power
        // (`onSourceBasePower`, issues.md I60); Dive hides under water (Surf, Whirlpool reach it
        // and deal double); Phantom Force and Shadow Force vanish (`onInvulnerability: false`)
        // and break through protection as they strike (`breaksProtect`, the snapshot's).
        MoveId::BOUNCE => MoveBehavior {
            two_turn: Some(TwoTurnSpec {
                skip: ChargeSkip::Never,
                invulnerable: Some(SemiInvulnerableKind::Flying),
                charge_boost: None,
                bonus_stage: DamageBonusStage::BasePower,
            }),
            ..MoveBehavior::default()
        },
        MoveId::DIVE => MoveBehavior {
            two_turn: Some(TwoTurnSpec {
                skip: ChargeSkip::Never,
                invulnerable: Some(SemiInvulnerableKind::Underwater),
                charge_boost: None,
                bonus_stage: DamageBonusStage::FinalDamage,
            }),
            ..MoveBehavior::default()
        },
        MoveId::PHANTOM_FORCE | MoveId::SHADOW_FORCE => MoveBehavior {
            two_turn: Some(TwoTurnSpec {
                skip: ChargeSkip::Never,
                invulnerable: Some(SemiInvulnerableKind::Vanished),
                charge_boost: None,
                bonus_stage: DamageBonusStage::FinalDamage,
            }),
            ..MoveBehavior::default()
        },
        // Solar Blade charges and weakens like Solar Beam (its own `onTryMove` / `onBasePower`).
        MoveId::SOLAR_BEAM | MoveId::SOLAR_BLADE => MoveBehavior {
            two_turn: Some(TwoTurnSpec {
                skip: ChargeSkip::InSun,
                invulnerable: None,
                charge_boost: None,
                bonus_stage: DamageBonusStage::FinalDamage,
            }),
            power_boost: Some(PowerBoost {
                condition: PowerCondition::WeakeningWeather,
                modifier: 2048,
            }),
            charge_fails_asleep: true,
            ..MoveBehavior::default()
        },
        // Charging moves with nothing on the charging turn but `-prepare` (§15.5): Razor Wind and
        // Sky Attack (Gen 1-2 also declare `onPrepareHit`), Freeze Shock, Ice Burn, Geomancy (a
        // status move: its boosts come on the second turn).
        MoveId::RAZOR_WIND
        | MoveId::SKY_ATTACK
        | MoveId::FREEZE_SHOCK
        | MoveId::ICE_BURN
        | MoveId::GEOMANCY => MoveBehavior {
            two_turn: Some(TwoTurnSpec {
                skip: ChargeSkip::Never,
                invulnerable: None,
                charge_boost: None,
                bonus_stage: DamageBonusStage::FinalDamage,
            }),
            charge_fails_asleep: true,
            ..MoveBehavior::default()
        },
        // Charging moves that raise the user's stat as they charge (`this.boost` in `onTryMove`,
        // §15.5): Skull Bash's Defense (Gen 1's has none: its gen1 `onTryMove`; Gen 1-2 also
        // declare `onPrepareHit`), Meteor Beam's and Electro Shot's Special Attack — Electro Shot
        // then attacks at once in the rain.
        MoveId::THRASH | MoveId::PETAL_DANCE | MoveId::OUTRAGE | MoveId::RAGING_FURY => {
            MoveBehavior {
                rampage: true,
                rampage_lock_at_start: true,
                ..MoveBehavior::default()
            }
        }
        MoveId::UPROAR => MoveBehavior {
            uproar: true,
            ..MoveBehavior::default()
        },
        MoveId::RAGE => MoveBehavior {
            rage: true,
            ..MoveBehavior::default()
        },
        MoveId::GLAIVE_RUSH => MoveBehavior {
            glaive_rush: true,
            ..MoveBehavior::default()
        },
        MoveId::IMPRISON => MoveBehavior {
            imprison_needs_shared_move: true,
            ..MoveBehavior::default()
        },
        MoveId::SKY_DROP => MoveBehavior {
            sky_drop: true,
            ..MoveBehavior::default()
        },
        MoveId::FUTURE_SIGHT | MoveId::DOOM_DESIRE => MoveBehavior {
            future_attack: true,
            ..MoveBehavior::default()
        },
        MoveId::SKULL_BASH => MoveBehavior {
            charge_fails_asleep: true,
            ..charging_boost(crate::state::Stat::Defense, ChargeSkip::Never)
        },
        MoveId::METEOR_BEAM => charging_boost(crate::state::Stat::SpecialAttack, ChargeSkip::Never),
        MoveId::ELECTRO_SHOT => {
            charging_boost(crate::state::Stat::SpecialAttack, ChargeSkip::InRain)
        }
        MoveId::BRICK_BREAK | MoveId::PSYCHIC_FANGS => MoveBehavior {
            breaks_screens: true,
            ..MoveBehavior::default()
        },
        MoveId::RAGING_BULL => MoveBehavior {
            breaks_screens: true,
            own_type: Some(OwnType::UserSpecies(&[
                (
                    crate::ids::SpeciesId::TAUROS_PALDEA_COMBAT,
                    crate::dex::PokemonType::Fighting,
                ),
                (
                    crate::ids::SpeciesId::TAUROS_PALDEA_BLAZE,
                    crate::dex::PokemonType::Fire,
                ),
                (
                    crate::ids::SpeciesId::TAUROS_PALDEA_AQUA,
                    crate::dex::PokemonType::Water,
                ),
            ])),
            ..MoveBehavior::default()
        },
        MoveId::AURORA_VEIL => MoveBehavior {
            try_use: Some(TryUse::InWeather(crate::state::WeatherKind::Snow)),
            ..MoveBehavior::default()
        },
        MoveId::GRASSY_GLIDE => MoveBehavior {
            terrain_priority: Some(crate::state::TerrainKind::Grassy),
            ..MoveBehavior::default()
        },
        MoveId::TERRAIN_PULSE => MoveBehavior {
            own_type: Some(OwnType::Terrain),
            ..MoveBehavior::default()
        },
        MoveId::EXPANDING_FORCE => MoveBehavior {
            power_boost: Some(PowerBoost {
                condition: PowerCondition::GroundedInTerrain(crate::state::TerrainKind::Psychic),
                modifier: 6144,
            }),
            terrain_spread: Some(crate::state::TerrainKind::Psychic),
            ..MoveBehavior::default()
        },
        MoveId::SECRET_POWER => MoveBehavior {
            terrain_secondaries: true,
            ..MoveBehavior::default()
        },
        // Gen 2-4 (the gen4 mod's `self.onHit`) clear as the self effects land; the inherited
        // `onAfterHit` then finds nothing left.
        MoveId::RAPID_SPIN => MoveBehavior {
            after_hit: Some(AfterHitEffect::ClearHazards),
            self_clears_hazards: true,
            ..MoveBehavior::default()
        },
        MoveId::MORTAL_SPIN => MoveBehavior {
            after_hit: Some(AfterHitEffect::ClearHazards),
            ..MoveBehavior::default()
        },
        MoveId::CHILLY_RECEPTION => MoveBehavior {
            turn_start_volatile: Some(crate::state::VolatileConditionKind::ChillyReception),
            ..MoveBehavior::default()
        },
        // Gen 5+ `priorityChargeCallback` + `beforeMoveCallback`, Gen 3-4 `beforeTurnCallback` +
        // `onTry`: the generation's data keeps one pair.
        MoveId::FOCUS_PUNCH => MoveBehavior {
            turn_start_volatile: Some(crate::state::VolatileConditionKind::FocusPunch),
            lost_focus_stops: true,
            lost_focus_fails: true,
            ..MoveBehavior::default()
        },
        MoveId::BEAK_BLAST => MoveBehavior {
            turn_start_volatile: Some(crate::state::VolatileConditionKind::BeakBlast),
            ends_turn_start_volatile: true,
            ..MoveBehavior::default()
        },
        MoveId::SHELL_TRAP => MoveBehavior {
            turn_start_volatile: Some(crate::state::VolatileConditionKind::ShellTrap),
            needs_armed_trap: true,
            ..MoveBehavior::default()
        },
        MoveId::OCTOLOCK => MoveBehavior {
            try_immunity: Some(TryImmunity::Trappable),
            ..MoveBehavior::default()
        },
        // The gen1 mod's `onTryMove` (a recharging target's turn ends) and `self` lock; later
        // generations bind through the move's `volatileStatus` alone.
        MoveId::BIND | MoveId::WRAP | MoveId::CLAMP | MoveId::FIRE_SPIN => MoveBehavior {
            binding_lock: true,
            ..MoveBehavior::default()
        },
        MoveId::THOUSAND_WAVES => MoveBehavior {
            hit_traps: Some(HitTrap::Target),
            ..MoveBehavior::default()
        },
        MoveId::JAW_LOCK => MoveBehavior {
            hit_traps: Some(HitTrap::Mutual),
            ..MoveBehavior::default()
        },
        // `secondary: { chance: 100, onHit }`: Shield Dust, Covert Cloak and Sheer Force take it
        // (DESIGN.md §15.15).
        MoveId::EERIE_SPELL => MoveBehavior {
            secondary_on_hit: Some(SecondaryOnHit {
                effect: crate::dex::SecondaryEffect::EerieSpell,
                requires: None,
            }),
            ..MoveBehavior::default()
        },
        // `secondary: { chance: 100, onHit }`: Shield Dust, Covert Cloak and Sheer Force take it.
        MoveId::ANCHOR_SHOT | MoveId::SPIRIT_SHACKLE => MoveBehavior {
            secondary_on_hit: Some(SecondaryOnHit {
                effect: crate::dex::SecondaryEffect::Volatile(
                    crate::state::VolatileConditionKind::Trapped,
                ),
                requires: None,
            }),
            ..MoveBehavior::default()
        },
        MoveId::GUARDIAN_OF_ALOLA => MoveBehavior {
            damage_override: Some(crate::dex::FixedDamage::ThreeQuartersTargetHp),
            ..MoveBehavior::default()
        },
        MoveId::MAX_AIRSTREAM => {
            max_effect(MaxMoveEffect::TeamBoost(&[(crate::state::Stat::Speed, 1)]))
        }
        MoveId::MAX_KNUCKLE => {
            max_effect(MaxMoveEffect::TeamBoost(&[(crate::state::Stat::Attack, 1)]))
        }
        MoveId::MAX_OOZE => max_effect(MaxMoveEffect::TeamBoost(&[(
            crate::state::Stat::SpecialAttack,
            1,
        )])),
        MoveId::MAX_STEELSPIKE => max_effect(MaxMoveEffect::TeamBoost(&[(
            crate::state::Stat::Defense,
            1,
        )])),
        MoveId::MAX_QUAKE => max_effect(MaxMoveEffect::TeamBoost(&[(
            crate::state::Stat::SpecialDefense,
            1,
        )])),
        MoveId::MAX_STRIKE => {
            max_effect(MaxMoveEffect::FoeDrop(&[(crate::state::Stat::Speed, -1)]))
        }
        MoveId::MAX_DARKNESS => max_effect(MaxMoveEffect::FoeDrop(&[(
            crate::state::Stat::SpecialDefense,
            -1,
        )])),
        MoveId::MAX_FLUTTERBY => max_effect(MaxMoveEffect::FoeDrop(&[(
            crate::state::Stat::SpecialAttack,
            -1,
        )])),
        MoveId::MAX_PHANTASM => {
            max_effect(MaxMoveEffect::FoeDrop(&[(crate::state::Stat::Defense, -1)]))
        }
        MoveId::MAX_WYRMWIND => {
            max_effect(MaxMoveEffect::FoeDrop(&[(crate::state::Stat::Attack, -1)]))
        }
        MoveId::MAX_FLARE => max_effect(MaxMoveEffect::Weather(crate::state::WeatherKind::Sun)),
        MoveId::MAX_GEYSER => max_effect(MaxMoveEffect::Weather(crate::state::WeatherKind::Rain)),
        MoveId::MAX_HAILSTORM => {
            max_effect(MaxMoveEffect::Weather(crate::state::WeatherKind::Snow))
        }
        MoveId::MAX_ROCKFALL => {
            max_effect(MaxMoveEffect::Weather(crate::state::WeatherKind::Sandstorm))
        }
        MoveId::MAX_LIGHTNING => {
            max_effect(MaxMoveEffect::Terrain(crate::state::TerrainKind::Electric))
        }
        MoveId::MAX_MINDSTORM => {
            max_effect(MaxMoveEffect::Terrain(crate::state::TerrainKind::Psychic))
        }
        MoveId::MAX_OVERGROWTH => {
            max_effect(MaxMoveEffect::Terrain(crate::state::TerrainKind::Grassy))
        }
        MoveId::MAX_STARFALL => {
            max_effect(MaxMoveEffect::Terrain(crate::state::TerrainKind::Misty))
        }
        MoveId::GENESIS_SUPERNOVA => MoveBehavior {
            z_terrain: Some(ZTerrain::Psychic),
            ..MoveBehavior::default()
        },
        MoveId::SPLINTERED_STORMSHARDS => MoveBehavior {
            hit_or_sub: Some(HitOrSubEffect::ClearTerrain),
            ..MoveBehavior::default()
        },
        MoveId::ICE_SPINNER => MoveBehavior {
            after_hit: Some(AfterHitEffect::ClearTerrain),
            ..MoveBehavior::default()
        },
        MoveId::STEEL_ROLLER => MoveBehavior {
            try_use: Some(TryUse::InTerrain),
            hit_or_sub: Some(HitOrSubEffect::ClearTerrain),
            ..MoveBehavior::default()
        },
        MoveId::CORE_ENFORCER => MoveBehavior {
            hit_or_sub: Some(HitOrSubEffect::SuppressAbilityOfMoved),
            ..MoveBehavior::default()
        },
        MoveId::FLAME_BURST => MoveBehavior {
            hit_or_sub: Some(HitOrSubEffect::SplashAdjacentAllies),
            ..MoveBehavior::default()
        },
        MoveId::PLASMA_FISTS => MoveBehavior {
            starts_ion_deluge: true,
            ..MoveBehavior::default()
        },
        MoveId::GRAV_APPLE => MoveBehavior {
            power_boost: Some(PowerBoost {
                condition: PowerCondition::FieldCondition(
                    crate::state::FieldConditionKind::Gravity,
                ),
                modifier: 6144,
            }),
            ..MoveBehavior::default()
        },
        MoveId::STONE_AXE => MoveBehavior {
            after_hit: Some(AfterHitEffect::LayHazard(
                crate::state::SideConditionKind::StealthRock,
            )),
            ..MoveBehavior::default()
        },
        MoveId::FIRE_PLEDGE | MoveId::GRASS_PLEDGE | MoveId::WATER_PLEDGE => MoveBehavior {
            pledge_combo: true,
            ..MoveBehavior::default()
        },
        MoveId::CEASELESS_EDGE => MoveBehavior {
            after_hit: Some(AfterHitEffect::LayHazard(
                crate::state::SideConditionKind::Spikes,
            )),
            ..MoveBehavior::default()
        },
        _ => MoveBehavior::default(),
    }
}

/// A retaliating move (DESIGN.md §15.8): its damage (`damageCallback`), its failure with nothing
/// to answer (`onTry`; Gen 2 Counter has none, its `damageCallback` fails) and where it goes.
/// A charging move whose `onTryMove` raises its user's `stat` by 1 as it charges.
fn charging_boost(stat: crate::state::Stat, skip: ChargeSkip) -> MoveBehavior {
    MoveBehavior {
        two_turn: Some(TwoTurnSpec {
            skip,
            invulnerable: None,
            charge_boost: Some((stat, 1)),
            bonus_stage: DamageBonusStage::FinalDamage,
        }),
        ..MoveBehavior::default()
    }
}

fn retaliation(kind: crate::dex::Retaliation) -> MoveBehavior {
    MoveBehavior {
        damage_override: Some(crate::dex::FixedDamage::Retaliation(kind)),
        try_use: Some(TryUse::StrikesBack(kind)),
        strikes_back_at: Some(kind),
        ..MoveBehavior::default()
    }
}

fn formula(power_formula: PowerFormula) -> MoveBehavior {
    MoveBehavior {
        power_formula: Some(power_formula),
        ..MoveBehavior::default()
    }
}

fn boost(condition: PowerCondition, modifier: u32) -> MoveBehavior {
    MoveBehavior {
        power_boost: Some(PowerBoost {
            condition,
            modifier,
        }),
        ..MoveBehavior::default()
    }
}

fn accuracy(weather_accuracy: WeatherAccuracy) -> MoveBehavior {
    MoveBehavior {
        weather_accuracy: Some(weather_accuracy),
        ..MoveBehavior::default()
    }
}
