//! Each item's behavior (`definition`): one lookup per item, a table, with the small constructors
//! and handlers it is written with.

use super::behavior::{
    BasePowerBoost, BoostFilter, DefensesBoost, EatEffect, FieldItemWhen, FinalDamageBoost,
    FlingEffect, HoldsForTheMove, ItemAfterBoostHandler, ItemBehavior, ItemMoveEdit, ItemUpdate,
    ModifyOffenseHandler, SpeciesCheck, SpeciesCritBoost, StatBoost, TakeRefusal, UsedOnHitWhen,
    WeakeningBerry,
};
use super::{
    air_balloon, berries, black_sludge, choice_band, clear_amulet, eject_button, eject_pack,
    field_items, focus_band, focus_sash, hit_items, leftovers, life_orb, metronome, red_card,
    rocky_helmet, stage_items, status_orb, sticky_barb,
};
use crate::dex::{MoveCategory, PokemonType};
use crate::effects::abilities::{
    AccuracyBoost, AccuracyModifier, AccuracyPercent, AccuracyStep, AccuracyWhen,
};
use crate::effects::{FractionalPriority, ResidualHandler, ResidualParticipant};
use crate::engine::{
    AfterHitHandler, BattleContext, DamageResolutionHandler, DamagingHitReactionHandler,
    EffectSource, OrderedHandler,
};
use crate::ids::{ItemId, PokemonId, SpeciesId};
use crate::rules::{BerryHeal, Fraction, HpShare, ResidualKind};
use crate::state::{NonVolatileStatus, Stat};

/// Booster Energy's `onStart`: the item has started (`effectState.started`), and its
/// `onUpdate` check runs at once.
pub fn booster_energy_start(ctx: &mut BattleContext<'_>, holder: PokemonId) {
    if let Some(state) = ctx.item_state_mut(holder) {
        state.started = true;
    }
    ctx.use_booster_energy(holder);
}

/// Gen 2 Berserk Gene at the top of the turn (`ItemBehavior::turn_start`).
pub fn berserk_gene_turn_start(ctx: &mut BattleContext<'_>, holder: PokemonId) {
    ctx.use_berserk_gene(holder);
}
/// The crowned forme the holder's Rusted Sword / Shield gives, and the item, for `BattleStart`.
pub fn battle_start_forme(
    ctx: &BattleContext<'_>,
    holder: PokemonId,
) -> Option<(ItemId, SpeciesId)> {
    // The raw field: the Pokémon is not on the field yet.
    let item = ctx.raw_held_item(holder)?;
    let (holder_species, forme) = match item {
        ItemId::RUSTED_SWORD => (SpeciesId::ZACIAN, SpeciesId::ZACIAN_CROWNED),
        ItemId::RUSTED_SHIELD => (SpeciesId::ZAMAZENTA, SpeciesId::ZAMAZENTA_CROWNED),
        _ => return None,
    };
    ctx.own_species(holder)
        .filter(|own| own.same_species(holder_species))
        .map(|_| (item, forme))
}

/// The move a Rusted Sword / Shield renames (Iron Head → Behemoth Blade / Bash).
pub const fn crowned_move_swap(item: ItemId) -> Option<(crate::ids::MoveId, crate::ids::MoveId)> {
    match item {
        ItemId::RUSTED_SWORD => Some((
            crate::ids::MoveId::IRON_HEAD,
            crate::ids::MoveId::BEHEMOTH_BLADE,
        )),
        ItemId::RUSTED_SHIELD => Some((
            crate::ids::MoveId::IRON_HEAD,
            crate::ids::MoveId::BEHEMOTH_BASH,
        )),
        _ => None,
    }
}

/// A Primal Orb's `onSwitchIn` (`isPrimalOrb`, priority −1): its holder reverts to its Primal
/// forme — permanent, no message of its own beyond the `-primal` the trace records — which is
/// what starts Primordial Sea / Desolate Land (the forme's ability starts as it is taken).
pub fn primal_reversion(ctx: &mut BattleContext<'_>, holder: PokemonId) {
    if !ctx.is_active(holder) || ctx.has_transformed(holder) {
        return;
    }
    let Some((item, _)) = ctx.held_item(holder) else {
        return;
    };
    let Some(own) = ctx.own_species(holder) else {
        return;
    };
    let forme = match item {
        ItemId::BLUE_ORB if own.same_species(SpeciesId::KYOGRE) => SpeciesId::KYOGRE_PRIMAL,
        ItemId::RED_ORB if own.same_species(SpeciesId::GROUDON) => SpeciesId::GROUDON_PRIMAL,
        _ => return,
    };
    // `-primal|holder|Red Orb` names the orb (R-M10-41).
    if ctx.fix_own_forme(
        holder,
        forme,
        crate::engine::FormeChangeKind::Permanent,
        EffectSource::Item {
            pokemon: holder,
            item,
        },
    ) {
        ctx.announce_item(holder, item, None);
    }
}

/// A Plate (DESIGN.md §43.4): the type booster of its type, the type it gives its holder's
/// Multitype and Judgment (`onPlate`), and none of them can be taken off an Arceus.
fn plate(move_type: PokemonType) -> ItemBehavior {
    ItemBehavior {
        plate: Some(move_type),
        take_refusal: Some(TakeRefusal::Species(SpeciesId::ARCEUS.dex)),
        ..type_boost(move_type)
    }
}

/// A Memory (DESIGN.md §43.4): the type it gives RKS System (Silvally) and Multi-Attack, and
/// none of them can be taken off a Silvally. No power boost of its own (Showdown's entry has no
/// `onBasePower`).
fn memory(move_type: PokemonType) -> ItemBehavior {
    ItemBehavior {
        memory: Some(move_type),
        take_refusal: Some(TakeRefusal::Species(SpeciesId::SILVALLY.dex)),
        ..ItemBehavior::default()
    }
}

/// A Drive (DESIGN.md §43.4): the type it gives Techno Blast, and none of them can be taken off
/// a Genesect.
fn drive(move_type: PokemonType) -> ItemBehavior {
    ItemBehavior {
        drive: Some(move_type),
        take_refusal: Some(TakeRefusal::Species(SpeciesId::GENESECT.dex)),
        ..ItemBehavior::default()
    }
}

/// The Arceus forme of `type_` (the dex's own numbering).
pub fn arceus_forme(type_: PokemonType) -> SpeciesId {
    use crate::ids::SpeciesId as S;
    match type_ {
        PokemonType::Bug => S::ARCEUS_BUG,
        PokemonType::Dark => S::ARCEUS_DARK,
        PokemonType::Dragon => S::ARCEUS_DRAGON,
        PokemonType::Electric => S::ARCEUS_ELECTRIC,
        PokemonType::Fairy => S::ARCEUS_FAIRY,
        PokemonType::Fighting => S::ARCEUS_FIGHTING,
        PokemonType::Fire => S::ARCEUS_FIRE,
        PokemonType::Flying => S::ARCEUS_FLYING,
        PokemonType::Ghost => S::ARCEUS_GHOST,
        PokemonType::Grass => S::ARCEUS_GRASS,
        PokemonType::Ground => S::ARCEUS_GROUND,
        PokemonType::Ice => S::ARCEUS_ICE,
        PokemonType::Poison => S::ARCEUS_POISON,
        PokemonType::Psychic => S::ARCEUS_PSYCHIC,
        PokemonType::Rock => S::ARCEUS_ROCK,
        PokemonType::Steel => S::ARCEUS_STEEL,
        PokemonType::Water => S::ARCEUS_WATER,
        _ => SpeciesId::ARCEUS,
    }
}

/// A species' own two types ×1.2 (the creation trio's orbs and crystals; Showdown
/// `onBasePowerPriority` 15, `chainModify([4915, 4096])`).
fn species_power(species: &'static [SpeciesId], types: &'static [PokemonType]) -> BasePowerBoost {
    BasePowerBoost {
        filter: BoostFilter::SpeciesAndMoveTypes(species, types),
        numerator: 4915,
        priority: 15,
        stat_numerator: 4096,
    }
}

/// An Ogerpon mask (DESIGN.md §43.4): ×1.2 to every move of its formes, and not taken off an
/// Ogerpon.
fn mask(formes: &'static [SpeciesId], ogerpon: u16) -> ItemBehavior {
    ItemBehavior {
        base_power_boost: Some(BasePowerBoost {
            filter: BoostFilter::OwnFormes(formes),
            numerator: 4915,
            priority: 15,
            stat_numerator: 4096,
        }),
        take_refusal: Some(TakeRefusal::Species(ogerpon)),
        ..ItemBehavior::default()
    }
}

fn type_boost(move_type: PokemonType) -> ItemBehavior {
    ItemBehavior {
        base_power_boost: Some(BasePowerBoost {
            filter: BoostFilter::MoveType(move_type),
            numerator: 4915,
            priority: 15,
            stat_numerator: 4505,
        }),
        ..ItemBehavior::default()
    }
}

fn category_boost(category: MoveCategory) -> ItemBehavior {
    ItemBehavior {
        base_power_boost: Some(BasePowerBoost {
            filter: BoostFilter::Category(category),
            numerator: 4505,
            priority: 16,
            stat_numerator: 4096,
        }),
        ..ItemBehavior::default()
    }
}

/// A gem of `move_type` (`ItemBehavior::gem`).
fn gem(move_type: PokemonType) -> ItemBehavior {
    ItemBehavior {
        gem: Some(move_type),
        ..ItemBehavior::default()
    }
}

/// A resist berry: a super-effective hit of `move_type` is halved and the berry eaten.
fn resist_berry(move_type: PokemonType) -> ItemBehavior {
    ItemBehavior {
        weakening_berry: Some(WeakeningBerry {
            move_type,
            super_effective_only: true,
        }),
        eat_effect: Some(EatEffect::Nothing),
        ..ItemBehavior::default()
    }
}

/// A species' own item doubling one of its stats (`onModify*`, chainModify(2)).
const fn doubles(species: &'static [SpeciesId], priority: i16) -> Option<StatBoost> {
    Some(StatBoost {
        species,
        numerator: 8192,
        priority,
        check: SpeciesCheck::ByGeneration,
    })
}

/// Metal Powder's and Quick Powder's doubling: only an untransformed holder.
const fn untransformed_doubles(species: &'static [SpeciesId], priority: i16) -> Option<StatBoost> {
    Some(StatBoost {
        species,
        numerator: 8192,
        priority,
        check: SpeciesCheck::Untransformed,
    })
}

const PIKACHU: &[SpeciesId] = &[SpeciesId::PIKACHU];
const CLAMPERL: &[SpeciesId] = &[SpeciesId::CLAMPERL];
const LATI: &[SpeciesId] = &[SpeciesId::LATIAS, SpeciesId::LATIOS];

pub fn definition(item: ItemId) -> ItemBehavior {
    match item {
        ItemId::CHARCOAL => type_boost(PokemonType::Fire),
        ItemId::MYSTIC_WATER => type_boost(PokemonType::Water),
        ItemId::MAGNET => type_boost(PokemonType::Electric),
        ItemId::MIRACLE_SEED => type_boost(PokemonType::Grass),
        ItemId::NEVER_MELT_ICE => type_boost(PokemonType::Ice),
        ItemId::BLACK_BELT => type_boost(PokemonType::Fighting),
        ItemId::POISON_BARB => ItemBehavior {
            fling_effect: Some(FlingEffect::Status(NonVolatileStatus::Poison)),
            ..type_boost(PokemonType::Poison)
        },
        ItemId::SOFT_SAND => type_boost(PokemonType::Ground),
        ItemId::SHARP_BEAK => type_boost(PokemonType::Flying),
        ItemId::TWISTED_SPOON => type_boost(PokemonType::Psychic),
        ItemId::SILVER_POWDER => type_boost(PokemonType::Bug),
        ItemId::HARD_STONE => type_boost(PokemonType::Rock),
        ItemId::SPELL_TAG => type_boost(PokemonType::Ghost),
        ItemId::DRAGON_FANG => type_boost(PokemonType::Dragon),
        ItemId::BLACK_GLASSES => type_boost(PokemonType::Dark),
        ItemId::METAL_COAT => type_boost(PokemonType::Steel),
        ItemId::SILK_SCARF | ItemId::PINK_BOW | ItemId::POLKADOT_BOW => {
            type_boost(PokemonType::Normal)
        }
        // A type booster only where the generation's item declares it (Gen 2).
        ItemId::DRAGON_SCALE => type_boost(PokemonType::Dragon),
        ItemId::FAIRY_FEATHER => type_boost(PokemonType::Fairy),
        ItemId::ODD_INCENSE => type_boost(PokemonType::Psychic),
        ItemId::ROCK_INCENSE => type_boost(PokemonType::Rock),
        ItemId::ROSE_INCENSE => type_boost(PokemonType::Grass),
        ItemId::WAVE_INCENSE => type_boost(PokemonType::Water),
        // Gen 3: `onModifySpA`, chainModify(1.05).
        ItemId::SEA_INCENSE => ItemBehavior {
            base_power_boost: Some(BasePowerBoost {
                stat_numerator: 4300,
                ..type_boost(PokemonType::Water).base_power_boost.unwrap()
            }),
            ..ItemBehavior::default()
        },
        // Gen 3-6 ×1.5 to Latias' and Latios' Special Attack and Special Defense; from Gen 7
        // ×1.2 to their Psychic and Dragon moves.
        ItemId::SOUL_DEW => ItemBehavior {
            base_power_boost: Some(BasePowerBoost {
                filter: BoostFilter::SpeciesAndMoveTypes(
                    LATI,
                    &[PokemonType::Psychic, PokemonType::Dragon],
                ),
                numerator: 4915,
                priority: 15,
                stat_numerator: 4096,
            }),
            special_attack_boost: Some(StatBoost {
                species: LATI,
                numerator: 6144,
                priority: 1,
                check: SpeciesCheck::ByGeneration,
            }),
            special_defense_boost: Some(StatBoost {
                species: LATI,
                numerator: 6144,
                priority: 2,
                check: SpeciesCheck::ByGeneration,
            }),
            ..ItemBehavior::default()
        },
        // Gen 3 Special Attack only, Gen 4 the power of every move (priority 0), Gen 5+ Attack
        // and Special Attack; Gen 2's lives in `StatRules::species_item_stats`.
        ItemId::LIGHT_BALL => ItemBehavior {
            base_power_boost: Some(BasePowerBoost {
                filter: BoostFilter::Species(PIKACHU),
                numerator: 8192,
                priority: 0,
                stat_numerator: 4096,
            }),
            attack_boost: doubles(PIKACHU, 1),
            special_attack_boost: doubles(PIKACHU, 1),
            fling_effect: Some(FlingEffect::Status(NonVolatileStatus::Paralysis)),
            ..ItemBehavior::default()
        },
        ItemId::THICK_CLUB => ItemBehavior {
            attack_boost: doubles(&[SpeciesId::CUBONE, SpeciesId::MAROWAK], 1),
            ..ItemBehavior::default()
        },
        // A Ditto that has not transformed (`!pokemon.transformed`).
        ItemId::METAL_POWDER => ItemBehavior {
            defense_boost: untransformed_doubles(&[SpeciesId::DITTO], 2),
            ..ItemBehavior::default()
        },
        ItemId::DEEP_SEA_TOOTH => ItemBehavior {
            special_attack_boost: doubles(CLAMPERL, 1),
            ..ItemBehavior::default()
        },
        ItemId::DEEP_SEA_SCALE => ItemBehavior {
            special_defense_boost: doubles(CLAMPERL, 2),
            ..ItemBehavior::default()
        },
        ItemId::POWER_HERB => ItemBehavior {
            skips_charge: true,
            ..ItemBehavior::default()
        },
        ItemId::MUSCLE_BAND => category_boost(MoveCategory::Physical),
        ItemId::SCOPE_LENS | ItemId::RAZOR_CLAW => ItemBehavior {
            crit_ratio_boost: 1,
            ..ItemBehavior::default()
        },
        // Gen 2-7 Farfetch'd; Gen 8 Farfetch'd (the Galarian one too) and Sirfetch'd.
        ItemId::STICK | ItemId::LEEK => ItemBehavior {
            species_crit_boost: Some(SpeciesCritBoost {
                species: &[SpeciesId::FARFETCH_D, SpeciesId::SIRFETCH_D],
                stages: 2,
            }),
            ..ItemBehavior::default()
        },
        ItemId::LUCKY_PUNCH => ItemBehavior {
            species_crit_boost: Some(SpeciesCritBoost {
                species: &[SpeciesId::CHANSEY],
                stages: 2,
            }),
            ..ItemBehavior::default()
        },
        ItemId::EVIOLITE => ItemBehavior {
            unevolved_defenses: Some(DefensesBoost {
                numerator: 6144,
                priority: 2,
            }),
            ..ItemBehavior::default()
        },
        // Showdown also spares Me First, which the engine does not implement (Taunt's check
        // spares nothing either).
        ItemId::ASSAULT_VEST => ItemBehavior {
            special_defense_boost: Some(StatBoost {
                species: &[],
                numerator: 6144,
                priority: 1,
                check: SpeciesCheck::ByGeneration,
            }),
            disables_status_moves: true,
            ..ItemBehavior::default()
        },
        ItemId::PUNCHING_GLOVE => ItemBehavior {
            base_power_boost: Some(BasePowerBoost {
                filter: BoostFilter::Punch,
                numerator: 4506,
                priority: 23,
                stat_numerator: 4096,
            }),
            move_edit: Some(ItemMoveEdit {
                punch_no_contact: true,
                ..ItemMoveEdit::default()
            }),
            ..ItemBehavior::default()
        },
        ItemId::KINGS_ROCK | ItemId::RAZOR_FANG => ItemBehavior {
            move_edit: Some(ItemMoveEdit {
                adds_flinch: true,
                ..ItemMoveEdit::default()
            }),
            fling_effect: Some(FlingEffect::Flinch),
            ..ItemBehavior::default()
        },
        ItemId::LOADED_DICE => ItemBehavior {
            move_edit: Some(ItemMoveEdit {
                loaded_dice: true,
                ..ItemMoveEdit::default()
            }),
            ..ItemBehavior::default()
        },
        ItemId::WISE_GLASSES => category_boost(MoveCategory::Special),
        ItemId::LIFE_ORB => ItemBehavior {
            final_damage_boost: Some(FinalDamageBoost {
                numerator: 5324,
                only_super_effective: false,
            }),
            after_move_self: Some(life_orb::after_move_self),
            damage_phase2: Some(Fraction::new(13, 10)),
            ..ItemBehavior::default()
        },
        ItemId::EXPERT_BELT => ItemBehavior {
            final_damage_boost: Some(FinalDamageBoost {
                numerator: 4915,
                only_super_effective: true,
            }),
            ..ItemBehavior::default()
        },
        ItemId::METRONOME => ItemBehavior {
            switch_in: Some(metronome::switch_in),
            condition: Some(crate::state::VolatileConditionKind::Metronome),
            ..ItemBehavior::default()
        },
        ItemId::QUICK_CLAW => ItemBehavior {
            fractional_priority: Some(FractionalPriority::QuickClaw),
            ..ItemBehavior::default()
        },
        ItemId::LAGGING_TAIL | ItemId::FULL_INCENSE => ItemBehavior {
            fractional_priority: Some(FractionalPriority::Delay),
            ..ItemBehavior::default()
        },
        ItemId::SAFETY_GOGGLES => ItemBehavior {
            weather_and_powder_immune: true,
            ..ItemBehavior::default()
        },
        ItemId::UTILITY_UMBRELLA => ItemBehavior {
            umbrella: true,
            ..ItemBehavior::default()
        },
        ItemId::POWER_ANKLET
        | ItemId::POWER_BAND
        | ItemId::POWER_BELT
        | ItemId::POWER_BRACER
        | ItemId::POWER_LENS
        | ItemId::POWER_WEIGHT
        | ItemId::MACHO_BRACE => ItemBehavior {
            modify_speed: Some(Fraction::new(1, 2)),
            ..ItemBehavior::default()
        },
        ItemId::IRON_BALL => ItemBehavior {
            modify_speed: Some(Fraction::new(1, 2)),
            flying_holder_takes_ground_neutrally: true,
            ..ItemBehavior::default()
        },
        // A Ditto that has not transformed, like Metal Powder.
        ItemId::QUICK_POWDER => ItemBehavior {
            speed_boost: untransformed_doubles(&[SpeciesId::DITTO], 0),
            ..ItemBehavior::default()
        },
        ItemId::FLOAT_STONE => ItemBehavior {
            weight_modifier: Some(Fraction::new(1, 2)),
            ..ItemBehavior::default()
        },
        // Gen 2 `accuracy - 20` on the byte; the cartridge's hold-effect parameter 10 (Gen 3-4);
        // [3686, 4096] from Gen 5.
        ItemId::BRIGHT_POWDER => ItemBehavior {
            evasion_boost: Some(AccuracyBoost {
                when: AccuracyWhen::Always,
                modifier: AccuracyModifier {
                    byte_penalty: 20,
                    ..AccuracyModifier::new(3686, 90, AccuracyStep::TargetItem)
                },
            }),
            ..ItemBehavior::default()
        },
        ItemId::LAX_INCENSE => ItemBehavior {
            evasion_boost: Some(AccuracyBoost {
                when: AccuracyWhen::Always,
                modifier: AccuracyModifier {
                    percent: AccuracyPercent::LaxIncense,
                    ..AccuracyModifier::new(3686, 90, AccuracyStep::TargetItem)
                },
            }),
            ..ItemBehavior::default()
        },
        ItemId::WIDE_LENS => ItemBehavior {
            accuracy_boost: Some(AccuracyBoost {
                when: AccuracyWhen::Always,
                modifier: AccuracyModifier::new(4505, 110, AccuracyStep::UserItem),
            }),
            ..ItemBehavior::default()
        },
        ItemId::ZOOM_LENS => ItemBehavior {
            accuracy_boost: Some(AccuracyBoost {
                when: AccuracyWhen::OpponentMoved,
                modifier: AccuracyModifier::new(4915, 120, AccuracyStep::UserItem),
            }),
            ..ItemBehavior::default()
        },
        ItemId::BUG_GEM => gem(PokemonType::Bug),
        ItemId::DARK_GEM => gem(PokemonType::Dark),
        ItemId::DRAGON_GEM => gem(PokemonType::Dragon),
        ItemId::ELECTRIC_GEM => gem(PokemonType::Electric),
        ItemId::FIGHTING_GEM => gem(PokemonType::Fighting),
        ItemId::FIRE_GEM => gem(PokemonType::Fire),
        ItemId::FLYING_GEM => gem(PokemonType::Flying),
        ItemId::GHOST_GEM => gem(PokemonType::Ghost),
        ItemId::GRASS_GEM => gem(PokemonType::Grass),
        ItemId::GROUND_GEM => gem(PokemonType::Ground),
        ItemId::ICE_GEM => gem(PokemonType::Ice),
        ItemId::NORMAL_GEM => gem(PokemonType::Normal),
        ItemId::POISON_GEM => gem(PokemonType::Poison),
        ItemId::PSYCHIC_GEM => gem(PokemonType::Psychic),
        ItemId::ROCK_GEM => gem(PokemonType::Rock),
        ItemId::STEEL_GEM => gem(PokemonType::Steel),
        ItemId::WATER_GEM => gem(PokemonType::Water),
        ItemId::OCCA_BERRY => resist_berry(PokemonType::Fire),
        ItemId::PASSHO_BERRY => resist_berry(PokemonType::Water),
        ItemId::WACAN_BERRY => resist_berry(PokemonType::Electric),
        ItemId::RINDO_BERRY => resist_berry(PokemonType::Grass),
        ItemId::YACHE_BERRY => resist_berry(PokemonType::Ice),
        ItemId::CHOPLE_BERRY => resist_berry(PokemonType::Fighting),
        ItemId::KEBIA_BERRY => resist_berry(PokemonType::Poison),
        ItemId::SHUCA_BERRY => resist_berry(PokemonType::Ground),
        ItemId::COBA_BERRY => resist_berry(PokemonType::Flying),
        ItemId::PAYAPA_BERRY => resist_berry(PokemonType::Psychic),
        ItemId::TANGA_BERRY => resist_berry(PokemonType::Bug),
        ItemId::CHARTI_BERRY => resist_berry(PokemonType::Rock),
        ItemId::KASIB_BERRY => resist_berry(PokemonType::Ghost),
        ItemId::HABAN_BERRY => resist_berry(PokemonType::Dragon),
        ItemId::COLBUR_BERRY => resist_berry(PokemonType::Dark),
        ItemId::BABIRI_BERRY => resist_berry(PokemonType::Steel),
        ItemId::ROSELI_BERRY => resist_berry(PokemonType::Fairy),
        // Normal moves whatever their effectiveness.
        ItemId::CHILAN_BERRY => ItemBehavior {
            weakening_berry: Some(WeakeningBerry {
                move_type: PokemonType::Normal,
                super_effective_only: false,
            }),
            eat_effect: Some(EatEffect::Nothing),
            ..ItemBehavior::default()
        },
        // Arceus's Plates: a type booster that also fixes its holder's type (and Judgment's).
        ItemId::DRACO_PLATE => plate(PokemonType::Dragon),
        ItemId::DREAD_PLATE => plate(PokemonType::Dark),
        ItemId::EARTH_PLATE => plate(PokemonType::Ground),
        ItemId::FIST_PLATE => plate(PokemonType::Fighting),
        ItemId::FLAME_PLATE => plate(PokemonType::Fire),
        ItemId::ICICLE_PLATE => plate(PokemonType::Ice),
        ItemId::INSECT_PLATE => plate(PokemonType::Bug),
        ItemId::IRON_PLATE => plate(PokemonType::Steel),
        ItemId::MEADOW_PLATE => plate(PokemonType::Grass),
        ItemId::MIND_PLATE => plate(PokemonType::Psychic),
        ItemId::PIXIE_PLATE => plate(PokemonType::Fairy),
        ItemId::SKY_PLATE => plate(PokemonType::Flying),
        ItemId::SPLASH_PLATE => plate(PokemonType::Water),
        ItemId::SPOOKY_PLATE => plate(PokemonType::Ghost),
        ItemId::STONE_PLATE => plate(PokemonType::Rock),
        ItemId::TOXIC_PLATE => plate(PokemonType::Poison),
        ItemId::ZAP_PLATE => plate(PokemonType::Electric),
        // Silvally's Memories: they fix its RKS System type and Multi-Attack's type.
        ItemId::BUG_MEMORY => memory(PokemonType::Bug),
        ItemId::DARK_MEMORY => memory(PokemonType::Dark),
        ItemId::DRAGON_MEMORY => memory(PokemonType::Dragon),
        ItemId::ELECTRIC_MEMORY => memory(PokemonType::Electric),
        ItemId::FAIRY_MEMORY => memory(PokemonType::Fairy),
        ItemId::FIGHTING_MEMORY => memory(PokemonType::Fighting),
        ItemId::FIRE_MEMORY => memory(PokemonType::Fire),
        ItemId::FLYING_MEMORY => memory(PokemonType::Flying),
        ItemId::GHOST_MEMORY => memory(PokemonType::Ghost),
        ItemId::GRASS_MEMORY => memory(PokemonType::Grass),
        ItemId::GROUND_MEMORY => memory(PokemonType::Ground),
        ItemId::ICE_MEMORY => memory(PokemonType::Ice),
        ItemId::POISON_MEMORY => memory(PokemonType::Poison),
        ItemId::PSYCHIC_MEMORY => memory(PokemonType::Psychic),
        ItemId::ROCK_MEMORY => memory(PokemonType::Rock),
        ItemId::STEEL_MEMORY => memory(PokemonType::Steel),
        ItemId::WATER_MEMORY => memory(PokemonType::Water),
        // Genesect's Drives: they fix Techno Blast's type.
        ItemId::BURN_DRIVE => drive(PokemonType::Fire),
        ItemId::CHILL_DRIVE => drive(PokemonType::Ice),
        ItemId::DOUSE_DRIVE => drive(PokemonType::Water),
        ItemId::SHOCK_DRIVE => drive(PokemonType::Electric),
        // Protective Pads: no callback of its own (Showdown handles them inside the simulator's
        // `checkMoveMakesContact`), so they carry this flag alone.
        ItemId::PROTECTIVE_PADS => ItemBehavior {
            pads_no_contact: true,
            ..ItemBehavior::default()
        },
        ItemId::RING_TARGET => ItemBehavior {
            negates_type_immunity: true,
            ..ItemBehavior::default()
        },
        ItemId::MAIL => ItemBehavior {
            take_refusal: Some(TakeRefusal::Mail),
            ..ItemBehavior::default()
        },
        // The crowned formes live in the `zacian` / `zamazenta` species conditions' BattleStart
        // (DESIGN.md §43.4, R269): the item itself only refuses to be taken.
        ItemId::RUSTED_SWORD => ItemBehavior {
            take_refusal: Some(TakeRefusal::Species(SpeciesId::ZACIAN.dex)),
            ..ItemBehavior::default()
        },
        ItemId::RUSTED_SHIELD => ItemBehavior {
            take_refusal: Some(TakeRefusal::Species(SpeciesId::ZAMAZENTA.dex)),
            ..ItemBehavior::default()
        },
        // The orbs of the creation trio (and Gen 9's crystals): ×1.2 to the holder's own two
        // types. Showdown reads the species it battles as in Gen 4, its own from Gen 5
        // (`item_species`).
        ItemId::ADAMANT_ORB | ItemId::ADAMANT_CRYSTAL => ItemBehavior {
            base_power_boost: Some(species_power(
                &[SpeciesId::DIALGA],
                &[PokemonType::Steel, PokemonType::Dragon],
            )),
            take_refusal: (item == ItemId::ADAMANT_CRYSTAL)
                .then_some(TakeRefusal::Species(SpeciesId::DIALGA.dex)),
            ..ItemBehavior::default()
        },
        ItemId::LUSTROUS_ORB | ItemId::LUSTROUS_GLOBE => ItemBehavior {
            base_power_boost: Some(species_power(
                &[SpeciesId::PALKIA],
                &[PokemonType::Water, PokemonType::Dragon],
            )),
            take_refusal: (item == ItemId::LUSTROUS_GLOBE)
                .then_some(TakeRefusal::Species(SpeciesId::PALKIA.dex)),
            ..ItemBehavior::default()
        },
        ItemId::GRISEOUS_ORB | ItemId::GRISEOUS_CORE => ItemBehavior {
            base_power_boost: Some(species_power(
                &[SpeciesId::GIRATINA],
                &[PokemonType::Ghost, PokemonType::Dragon],
            )),
            // Not from a Giratina (Gen 5-8); Gen 4 refuses it outright, whoever holds it
            // (`ItemTransferRules::griseous_orb_never_taken`).
            take_refusal: Some(TakeRefusal::Species(SpeciesId::GIRATINA.dex)),
            refuses_take_always: item == ItemId::GRISEOUS_ORB,
            // Gen 4's `onSetAbility: false` (the cartridge's Skill Swap, Role Play and Worry
            // Seed checks, issues.md I81).
            refuses_ability_change: item == ItemId::GRISEOUS_ORB,
            ..ItemBehavior::default()
        },
        // Ogerpon's masks: ×1.2 to every move while it holds the matching mask, and none can be
        // taken off an Ogerpon.
        ItemId::CORNERSTONE_MASK => mask(
            &[
                SpeciesId::OGERPON_CORNERSTONE,
                SpeciesId::OGERPON_CORNERSTONE_TERA,
            ],
            SpeciesId::OGERPON.dex,
        ),
        ItemId::HEARTHFLAME_MASK => mask(
            &[
                SpeciesId::OGERPON_HEARTHFLAME,
                SpeciesId::OGERPON_HEARTHFLAME_TERA,
            ],
            SpeciesId::OGERPON.dex,
        ),
        ItemId::WELLSPRING_MASK => mask(
            &[
                SpeciesId::OGERPON_WELLSPRING,
                SpeciesId::OGERPON_WELLSPRING_TERA,
            ],
            SpeciesId::OGERPON.dex,
        ),
        // The Primal Orbs: their holder reverts as it comes in (`onSwitchInPriority` −1),
        // which is the whole switch-in handler (`species_forme`).
        ItemId::BLUE_ORB => ItemBehavior {
            switch_in: Some(primal_reversion),
            switch_in_priority: -1,
            primal_orb: true,
            take_refusal: Some(TakeRefusal::Species(SpeciesId::KYOGRE.dex)),
            ..ItemBehavior::default()
        },
        ItemId::RED_ORB => ItemBehavior {
            switch_in: Some(primal_reversion),
            switch_in_priority: -1,
            primal_orb: true,
            take_refusal: Some(TakeRefusal::Species(SpeciesId::GROUDON.dex)),
            ..ItemBehavior::default()
        },
        ItemId::CHOICE_SCARF => ItemBehavior {
            boosts_suspended_by_dynamax: true,
            modify_speed: Some(Fraction::new(3, 2)),
            move_decided: Some(choice_band::move_decided),
            switch_in: Some(choice_band::switch_in),
            ..ItemBehavior::default()
        },
        ItemId::CHOICE_SPECS => ItemBehavior {
            boosts_suspended_by_dynamax: true,
            modify_offense: Some(OrderedHandler::new(
                0,
                choice_band::modify_special_offense as ModifyOffenseHandler,
            )),
            move_decided: Some(choice_band::move_decided),
            switch_in: Some(choice_band::switch_in),
            ..ItemBehavior::default()
        },
        ItemId::CHOICE_BAND => ItemBehavior {
            boosts_suspended_by_dynamax: true,
            modify_offense: Some(OrderedHandler::new(
                0,
                choice_band::modify_offense as ModifyOffenseHandler,
            )),
            move_decided: Some(choice_band::move_decided),
            switch_in: Some(choice_band::switch_in),
            ..ItemBehavior::default()
        },
        ItemId::LEFTOVERS => ItemBehavior {
            residual: Some(ResidualParticipant {
                kind: ResidualKind::Leftovers,
                handler: leftovers::residual as ResidualHandler,
            }),
            ..ItemBehavior::default()
        },
        ItemId::BLACK_SLUDGE => ItemBehavior {
            residual: Some(ResidualParticipant {
                kind: ResidualKind::BlackSludge,
                handler: black_sludge::residual as ResidualHandler,
            }),
            ..ItemBehavior::default()
        },
        ItemId::TOXIC_ORB => ItemBehavior {
            residual: Some(ResidualParticipant {
                kind: ResidualKind::StatusOrb,
                handler: status_orb::toxic_orb as ResidualHandler,
            }),
            fling_effect: Some(FlingEffect::Status(NonVolatileStatus::Toxic)),
            ..ItemBehavior::default()
        },
        ItemId::FLAME_ORB => ItemBehavior {
            residual: Some(ResidualParticipant {
                kind: ResidualKind::StatusOrb,
                handler: status_orb::flame_orb as ResidualHandler,
            }),
            fling_effect: Some(FlingEffect::Status(NonVolatileStatus::Burn)),
            ..ItemBehavior::default()
        },
        ItemId::EJECT_BUTTON => ItemBehavior {
            after_hit: Some(OrderedHandler::new(
                0,
                eject_button::after_hit as AfterHitHandler,
            )),
            ..ItemBehavior::default()
        },
        ItemId::RED_CARD => ItemBehavior {
            after_hit: Some(OrderedHandler::new(
                1,
                red_card::after_hit as AfterHitHandler,
            )),
            ..ItemBehavior::default()
        },
        // Gen 5+ `onDamage`, Gen 4 `onTryHit` (each generation's item has one of the two).
        ItemId::FOCUS_SASH => ItemBehavior {
            damage_resolution: Some(OrderedHandler::new(
                40,
                focus_sash::damage_resolution as DamageResolutionHandler,
            )),
            holds_for_the_move: Some(HoldsForTheMove::FromFullHp),
            ..ItemBehavior::default()
        },
        ItemId::ABSORB_BULB => hit_items::used_on_hit(
            UsedOnHitWhen::MoveType(crate::dex::PokemonType::Water),
            &[(Stat::SpecialAttack, 1)],
        ),
        ItemId::CELL_BATTERY => hit_items::used_on_hit(
            UsedOnHitWhen::MoveType(crate::dex::PokemonType::Electric),
            &[(Stat::Attack, 1)],
        ),
        ItemId::LUMINOUS_MOSS => hit_items::used_on_hit(
            UsedOnHitWhen::MoveType(crate::dex::PokemonType::Water),
            &[(Stat::SpecialDefense, 1)],
        ),
        ItemId::SNOWBALL => hit_items::used_on_hit(
            UsedOnHitWhen::MoveType(crate::dex::PokemonType::Ice),
            &[(Stat::Attack, 1)],
        ),
        ItemId::WEAKNESS_POLICY => hit_items::used_on_hit(
            UsedOnHitWhen::SuperEffective,
            &[(Stat::Attack, 2), (Stat::SpecialAttack, 2)],
        ),
        ItemId::ELECTRIC_SEED => field_items::used_on_field(
            FieldItemWhen::Terrain(crate::state::TerrainKind::Electric),
            &[(Stat::Defense, 1)],
        ),
        ItemId::GRASSY_SEED => field_items::used_on_field(
            FieldItemWhen::Terrain(crate::state::TerrainKind::Grassy),
            &[(Stat::Defense, 1)],
        ),
        ItemId::MISTY_SEED => field_items::used_on_field(
            FieldItemWhen::Terrain(crate::state::TerrainKind::Misty),
            &[(Stat::SpecialDefense, 1)],
        ),
        ItemId::PSYCHIC_SEED => field_items::used_on_field(
            FieldItemWhen::Terrain(crate::state::TerrainKind::Psychic),
            &[(Stat::SpecialDefense, 1)],
        ),
        ItemId::ROOM_SERVICE => {
            field_items::used_on_field(FieldItemWhen::TrickRoom, &[(Stat::Speed, -1)])
        }
        ItemId::ABILITY_SHIELD => ItemBehavior {
            refuses_ability_change: true,
            ..ItemBehavior::default()
        },
        ItemId::SHED_SHELL => ItemBehavior {
            frees_from_traps: true,
            ..ItemBehavior::default()
        },
        ItemId::WHITE_HERB => stage_items::white_herb(),
        ItemId::MIRROR_HERB => stage_items::mirror_herb(),
        ItemId::EJECT_PACK => eject_pack::eject_pack(),
        ItemId::SHELL_BELL => ItemBehavior {
            heals_off_damage_dealt: Some(Fraction::new(1, 8)),
            ..ItemBehavior::default()
        },
        ItemId::BIG_ROOT => ItemBehavior {
            boosts_absorbed_heals: true,
            ..ItemBehavior::default()
        },
        ItemId::DESTINY_KNOT => ItemBehavior {
            reciprocates_infatuation: true,
            ..ItemBehavior::default()
        },
        ItemId::THROAT_SPRAY => ItemBehavior {
            used_after_a_sound_move: Some(&[(Stat::SpecialAttack, 1)]),
            ..ItemBehavior::default()
        },
        ItemId::ADRENALINE_ORB => ItemBehavior {
            after_boost: Some(hit_items::adrenaline_orb as ItemAfterBoostHandler),
            ..ItemBehavior::default()
        },
        ItemId::JABOCA_BERRY => hit_items::recoil_berry(crate::dex::MoveCategory::Physical),
        ItemId::ROWAP_BERRY => hit_items::recoil_berry(crate::dex::MoveCategory::Special),
        ItemId::ENIGMA_BERRY => hit_items::enigma_berry(),
        ItemId::KEE_BERRY => hit_items::eaten_after_a_hit(
            crate::dex::MoveCategory::Physical,
            EatEffect::Boost(Stat::Defense),
        ),
        ItemId::MARANGA_BERRY => hit_items::eaten_after_a_hit(
            crate::dex::MoveCategory::Special,
            EatEffect::Boost(Stat::SpecialDefense),
        ),
        ItemId::FOCUS_BAND => ItemBehavior {
            damage_resolution: Some(OrderedHandler::new(
                40,
                focus_band::damage_resolution as DamageResolutionHandler,
            )),
            holds_for_the_move: Some(HoldsForTheMove::OnChance),
            ..ItemBehavior::default()
        },
        ItemId::COVERT_CLOAK => ItemBehavior {
            shields_secondaries: true,
            ..ItemBehavior::default()
        },
        ItemId::CLEAR_AMULET => ItemBehavior {
            try_stat_change: Some(clear_amulet::try_stat_change),
            ..ItemBehavior::default()
        },
        ItemId::CHERI_BERRY | ItemId::PRZ_CURE_BERRY => berries::status_berry(berries::PARALYSIS),
        ItemId::CHESTO_BERRY | ItemId::MINT_BERRY => berries::status_berry(berries::SLEEP),
        ItemId::PECHA_BERRY | ItemId::PSN_CURE_BERRY => berries::status_berry(berries::POISON),
        // Gen 2's Ice Berry cures a burn, its Burnt Berry thaws.
        ItemId::RAWST_BERRY | ItemId::ICE_BERRY => berries::status_berry(berries::BURN),
        ItemId::ASPEAR_BERRY | ItemId::BURNT_BERRY => berries::status_berry(berries::FREEZE),
        ItemId::PERSIM_BERRY | ItemId::BITTER_BERRY => berries::confusion_berry(),
        ItemId::LUM_BERRY | ItemId::MIRACLE_BERRY => berries::cure_all_berry(),
        // Gen 4+ `onUpdate`, Gen 3 `onResidual` (issues.md I34: the cartridge's end of turn).
        // Gen 4+ `onUpdate`, Gen 3 `onResidual` (Showdown gen3, pokeemerald `ENDTURN_ITEMS1`).
        ItemId::LIECHI_BERRY => berries::pinch_berry(EatEffect::Boost(Stat::Attack)),
        ItemId::GANLON_BERRY => berries::pinch_berry(EatEffect::Boost(Stat::Defense)),
        ItemId::SALAC_BERRY => berries::pinch_berry(EatEffect::Boost(Stat::Speed)),
        ItemId::PETAYA_BERRY => berries::pinch_berry(EatEffect::Boost(Stat::SpecialAttack)),
        ItemId::APICOT_BERRY => berries::pinch_berry(EatEffect::Boost(Stat::SpecialDefense)),
        ItemId::LANSAT_BERRY => berries::pinch_berry(EatEffect::FocusEnergy),
        // `onResidual` in every generation that has it; Gen 4 eats it at an `Update` instead
        // (`BerryRules::micle`, issues.md I42).
        ItemId::MICLE_BERRY => ItemBehavior {
            residual: Some(ResidualParticipant {
                kind: ResidualKind::MicleBerry,
                handler: berries::eat_at_pinch as ResidualHandler,
            }),
            eat_effect: Some(EatEffect::NextMoveAccuracy),
            ..ItemBehavior::default()
        },
        // Gen 4 `onBeforeTurn` / `onCustap`, Gen 5+ `onFractionalPriority`.
        ItemId::CUSTAP_BERRY => ItemBehavior {
            pinch_priority: true,
            eat_effect: Some(EatEffect::Nothing),
            ..ItemBehavior::default()
        },
        ItemId::STARF_BERRY => berries::pinch_berry(EatEffect::RandomBoost),
        // `onEat: false`: nothing to do in a battle (DESIGN.md R221).
        ItemId::RAZZ_BERRY
        | ItemId::BLUK_BERRY
        | ItemId::NANAB_BERRY
        | ItemId::WEPEAR_BERRY
        | ItemId::PINAP_BERRY
        | ItemId::POMEG_BERRY
        | ItemId::KELPSY_BERRY
        | ItemId::QUALOT_BERRY
        | ItemId::HONDEW_BERRY
        | ItemId::GREPA_BERRY
        | ItemId::TAMATO_BERRY
        | ItemId::CORNN_BERRY
        | ItemId::MAGOST_BERRY
        | ItemId::RABUTA_BERRY
        | ItemId::NOMEL_BERRY
        | ItemId::SPELON_BERRY
        | ItemId::PAMTRE_BERRY
        | ItemId::WATMEL_BERRY
        | ItemId::DURIN_BERRY
        | ItemId::BELUE_BERRY => ItemBehavior {
            eat_effect: Some(EatEffect::Inert),
            ..ItemBehavior::default()
        },
        ItemId::ORAN_BERRY => berries::healing_berry(EatEffect::Heal(BerryHeal::Fixed(10))),
        ItemId::SITRUS_BERRY => berries::healing_berry(EatEffect::SitrusHeal),
        // Gen 2 `onResidual` (pokecrystal `HandleHPHealingItem`).
        ItemId::BERRY => berries::healing_berry(EatEffect::Heal(BerryHeal::Fixed(10))),
        ItemId::GOLD_BERRY => berries::healing_berry(EatEffect::Heal(BerryHeal::Fixed(30))),
        ItemId::FIGY_BERRY => berries::confusion_berry_heal(crate::state::Stat::Attack),
        ItemId::WIKI_BERRY => berries::confusion_berry_heal(crate::state::Stat::SpecialAttack),
        ItemId::MAGO_BERRY => berries::confusion_berry_heal(crate::state::Stat::Speed),
        ItemId::AGUAV_BERRY => berries::confusion_berry_heal(crate::state::Stat::SpecialDefense),
        ItemId::IAPAPA_BERRY => berries::confusion_berry_heal(crate::state::Stat::Defense),
        // Gen 4-8 `onUpdate`, Gen 2 `onResidual`.
        ItemId::MENTAL_HERB => ItemBehavior {
            update: Some(ItemUpdate::CureVolatiles),
            fling_effect: Some(FlingEffect::CureMentalHerbVolatiles),
            ..ItemBehavior::default()
        },
        // Gen 4+ `onUpdate`; Gen 2-3 at the end of the turn (issues.md I49).
        ItemId::LEPPA_BERRY => berries::pp_berry(10),
        ItemId::MYSTERY_BERRY => berries::pp_berry(5),
        // `onStart` (switch-in priority −2), `onUpdate`, and `onTakeItem`: a Paradox Pokémon
        // keeps it (DESIGN.md R248, R249).
        ItemId::BOOSTER_ENERGY => ItemBehavior {
            switch_in: Some(crate::effects::items::booster_energy_start),
            switch_in_priority: -2,
            update: Some(ItemUpdate::BoosterEnergy),
            take_refusal: Some(TakeRefusal::Paradox),
            ..ItemBehavior::default()
        },
        ItemId::STICKY_BARB => sticky_barb::sticky_barb(),
        ItemId::BERSERK_GENE => ItemBehavior {
            turn_start: Some(berserk_gene_turn_start),
            ..ItemBehavior::default()
        },
        ItemId::BERRY_JUICE => ItemBehavior {
            update: Some(ItemUpdate::UseToHeal {
                at: HpShare::Half,
                amount: BerryHeal::Fixed(20),
            }),
            residual: Some(ResidualParticipant {
                kind: ResidualKind::Berry,
                handler: berries::use_juice as ResidualHandler,
            }),
            ..ItemBehavior::default()
        },
        ItemId::AIR_BALLOON => ItemBehavior {
            damaging_hit_reaction: Some(OrderedHandler::new(
                crate::effects::abilities::UNORDERED_REACTION,
                air_balloon::damaging_hit_reaction as DamagingHitReactionHandler,
            )),
            switch_in: Some(air_balloon::start),
            pops_on_substitute_hit: true,
            ..ItemBehavior::default()
        },
        ItemId::ROCKY_HELMET => ItemBehavior {
            damaging_hit_reaction: Some(OrderedHandler::new(
                2,
                rocky_helmet::damaging_hit_reaction as DamagingHitReactionHandler,
            )),
            ..ItemBehavior::default()
        },
        _ => ItemBehavior::default(),
    }
}

// The helpers below take the behavior the engine resolved for the generation
// (`engine::item_behavior`), never the raw table.
