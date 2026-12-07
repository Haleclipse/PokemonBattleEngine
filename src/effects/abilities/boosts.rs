//! The abilities' boosts and modifiers as data (`AbilityBehavior`'s fields): what an ability
//! multiplies, when, by how much.

use crate::ids::{AbilityId, PokemonId};
use crate::state::NonVolatileStatus;

/// When an ability's boost applies to the move being used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoostWhen {
    /// The move has this flag (Iron Fist: punch).
    Flag(MoveFlag),
    /// The move has recoil or crash damage (Reckless: `move.recoil || move.hasCrashDamage`).
    Recoil,
    /// The move has this type (Steelworker: Steel).
    MoveType(crate::dex::PokemonType),
    /// The move has this type and the holder is at a third of its max HP or below (Blaze).
    MoveTypeInAPinch(crate::dex::PokemonType),
    /// The holder has a major status (Guts).
    HolderStatused,
    /// The holder is at half its max HP or below (Defeatist).
    HolderAtHalfHp,
    /// A physical move by a poisoned holder (Toxic Boost).
    PoisonedAndPhysical,
    /// A special move by a burned holder (Flare Boost).
    BurnedAndSpecial,
    /// A move of one of these types in this weather (Sand Force).
    WeatherAndTypes(
        crate::state::WeatherKind,
        &'static [crate::dex::PokemonType],
    ),
    /// Every other active Pokémon has moved this turn (Analytic: `queue.willMove` over
    /// `getAllActive`; one sent back to the bench before its move — Eject Button — no longer
    /// counts).
    MovesLast,
    /// A move of one of these types (Thick Fat: Fire, Ice).
    MoveTypes(&'static [crate::dex::PokemonType]),
    /// The Pokémon on the other end of the move has not been on the field through a turn
    /// start (Stakeout: `!defender.activeTurns`).
    OpponentEnteredThisTurn,
    /// In this weather (Orichalcum Pulse: sun).
    Weather(crate::state::WeatherKind),
    /// Plus / Minus: an active Pokémon with `other` (or, from Gen 5, with either) —
    /// `DamageRules::plus_minus` says whose.
    PlusMinus { other: AbilityId },
    /// The move lost its secondaries to Sheer Force (`MoveFlags::sheer_force`), or is one Sheer
    /// Force boosts as it is (`MoveFlags::sheer_force_boost`).
    SheerForce,
    /// A physical move while Slow Start's countdown runs. (The Gen 7 mod reads the category the
    /// move's data gives, adding `onModifySpA` for a physical-in-data move made special — a
    /// Z-move; every move the engine has keeps its data category there.)
    SlowStart,
    /// The holder and the Pokémon on the other end of the move both have a gender (Rivalry).
    BothGendered,
    /// Always (Fur Coat).
    Always,
    /// In this terrain (Hadron Engine: Electric, Grass Pelt: Grassy; Showdown `isTerrain`).
    Terrain(crate::state::TerrainKind),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveFlag {
    Punch,
    Bite,
    Pulse,
    Slicing,
    Contact,
    Sound,
}

/// An ability's `onModifySpe` as data: `modifier` (4096-based, in the Speed chain) while the
/// field is in `when`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpeedBoost {
    pub when: SpeedWhen,
    pub modifier: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeedWhen {
    /// Surge Surfer: Electric Terrain (`isTerrain`).
    Terrain(crate::state::TerrainKind),
    /// Slow Start: its countdown is running (`AbilityState::slow_start`).
    SlowStart,
    /// Chlorophyll, Swift Swim, Sand Rush, Slush Rush: this weather as the holder sees it
    /// (`engine::weather_for`; Utility Umbrella only hides sun and rain).
    Weather(crate::state::WeatherKind),
    /// Quick Feet: the holder has a status (`pokemon.status`) — whose paralysis then leaves its
    /// Speed alone (`engine::stats::effective_speed`).
    Status,
}

impl SpeedBoost {
    /// The modifier for `holder` when it applies.
    pub fn modifier_for(
        &self,
        state: &crate::state::BattleState,
        rules: &crate::rules::ResolvedRules,
        holder: PokemonId,
    ) -> Option<u32> {
        let applies = match self.when {
            SpeedWhen::Terrain(terrain) => state.field.terrain.map(|t| t.kind) == Some(terrain),
            SpeedWhen::SlowStart => slow_start_running(state, holder),
            SpeedWhen::Weather(weather) => {
                crate::engine::weather_for(state, rules, holder) == Some(weather)
            }
            SpeedWhen::Status => state.pokemon(holder).is_some_and(|p| p.status.is_some()),
        };
        applies.then_some(self.modifier)
    }
}

/// An ability's `onWeather` (run for each active Pokémon in the weather's upkeep) as data: in
/// `weather` as the holder sees it (`engine::weather_for`: Dry Skin, Rain Dish and Solar Power
/// check `target.effectiveWeather()`, which Utility Umbrella changes for sun and rain only; Ice
/// Body and Gen 4 Hydration the weather's id, the same for them).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WeatherReaction {
    pub weather: crate::state::WeatherKind,
    pub effect: WeatherEffect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeatherEffect {
    /// Max HP divided by this, healed.
    Heal(u16),
    /// Max HP divided by this, lost (a non-move damage: Magic Guard stops it).
    Damage(u16),
    /// Its status cured (Hydration, `-activate`).
    CureStatus,
}

/// An ability's `onModifyDamage` as data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DamageBoost {
    pub when: DamageBoostWhen,
    /// 4096-based.
    pub modifier: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DamageBoostWhen {
    /// A critical hit (Sniper).
    Critical,
    /// A not very effective hit (Tinted Lens: `typeMod < 0`).
    NotVeryEffective,
    /// A super-effective hit (Neuroforce: `typeMod > 0`).
    SuperEffective,
}

/// An accuracy modifier in the form each generation's accuracy check uses
/// (`HitRules::accuracy_order`, DESIGN.md §15.7): Gen 5+ Showdown's 4096-based `chainModify`;
/// Gen 3-4 the cartridge's `hit rate × percent / 100`, floored, at the modifier's place in the
/// cartridge's fixed order (pokeemerald `Cmd_accuracycheck`, pokeplatinum
/// `BattleControllerPlayer_CheckMoveHitAccuracy`); Gen 2 what it takes off the accuracy byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccuracyModifier {
    pub chain: u32,
    pub percent: AccuracyPercent,
    pub step: AccuracyStep,
    /// Gen 2 (the gen2 mod's Bright Powder: `accuracy - 20`, not below 0).
    pub byte_penalty: u32,
}

impl AccuracyModifier {
    /// A modifier with no Gen 2 form (every ability's: Gen 2 has none).
    pub const fn new(chain: u32, percent: u32, step: AccuracyStep) -> Self {
        Self {
            chain,
            percent: AccuracyPercent::Fixed(percent),
            step,
            byte_penalty: 0,
        }
    }

    /// The Gen 3-4 percentage.
    pub fn percent(self, rules: &crate::rules::ResolvedRules) -> u32 {
        match self.percent {
            AccuracyPercent::Fixed(percent) => percent,
            AccuracyPercent::LaxIncense => rules.hits.lax_incense_percent,
        }
    }
}

/// A modifier's Gen 3-4 percentage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccuracyPercent {
    Fixed(u32),
    /// Lax Incense's hold-effect parameter differs by game (Emerald 5, Platinum 10):
    /// `HitRules::lax_incense_percent`.
    LaxIncense,
}

/// Where the Gen 3-4 cartridge applies a modifier, first to last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AccuracyStep {
    CompoundEyes,
    /// Sand Veil, Snow Cloak.
    WeatherEvasion,
    Hustle,
    TangledFeet,
    /// Bright Powder, Lax Incense.
    TargetItem,
    /// Wide Lens, Zoom Lens.
    UserItem,
}

/// When an accuracy modifier applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccuracyWhen {
    Always,
    /// A physical move (Hustle) — in Gen 3 one of a physical type
    /// (`HitRules::physical_accuracy_by_type`).
    Physical,
    /// In this weather (Sand Veil, Snow Cloak).
    Weather(crate::state::WeatherKind),
    /// The holder is confused (Tangled Feet).
    HolderConfused,
    /// The holder's opponent has already moved this turn (Zoom Lens: Showdown
    /// `!queue.willMove(target)`, the cartridge's `Battler_MovedThisTurn`).
    OpponentMoved,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccuracyBoost {
    pub when: AccuracyWhen,
    pub modifier: AccuracyModifier,
}

impl AccuracyBoost {
    /// The modifier for `move_def`, the holder being `holder` and the other side of the check
    /// `opponent`, when it applies.
    pub fn modifier_for(
        &self,
        state: &crate::state::BattleState,
        rules: &crate::rules::ResolvedRules,
        holder: PokemonId,
        opponent: PokemonId,
        move_def: &crate::dex::ResolvedMove,
    ) -> Option<AccuracyModifier> {
        let applies = match self.when {
            AccuracyWhen::Always => true,
            AccuracyWhen::Physical if rules.hits.physical_accuracy_by_type => {
                move_def.move_type.physical_before_split()
            }
            AccuracyWhen::Physical => move_def.category == crate::dex::MoveCategory::Physical,
            AccuracyWhen::Weather(weather) => {
                crate::engine::field_weather(state, rules) == Some(weather)
            }
            AccuracyWhen::HolderConfused => state.pokemon(holder).is_some_and(|p| {
                p.volatiles
                    .contains(crate::state::VolatileConditionKind::Confusion)
            }),
            AccuracyWhen::OpponentMoved => !state.will_move(opponent),
        };
        applies.then_some(self.modifier)
    }
}

/// An ability's `onSourceModifyDamage` as data: the damage its holder takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DamageTaken {
    /// ×0.75 on a super-effective hit (Filter, Solid Rock, Prism Armor: `typeMod > 0`).
    SuperEffective,
    /// ×0.5 at full HP (Multiscale, Shadow Shield).
    FullHp,
    /// ×0.5 from special moves (Ice Scales).
    Special,
    /// ×0.5 from sound moves (Punk Rock).
    Sound,
    /// Fluffy: ×2 from Fire moves, ×0.5 from contact moves (both: ×1).
    Fluffy,
}

impl DamageTaken {
    /// The 4096-based modifier on a hit by `move_def`, if any.
    pub fn modifier(
        self,
        holder: &crate::state::PokemonState,
        move_def: &crate::dex::ResolvedMove,
        type_effectiveness: crate::rules::Fraction,
    ) -> Option<u32> {
        match self {
            Self::SuperEffective => {
                (type_effectiveness.numerator > type_effectiveness.denominator).then_some(3072)
            }
            Self::FullHp => (holder.hp >= holder.max_hp).then_some(2048),
            Self::Special => {
                (move_def.category == crate::dex::MoveCategory::Special).then_some(2048)
            }
            Self::Sound => move_def.flags.sound.then_some(2048),
            Self::Fluffy => {
                let fire = move_def.move_type == crate::dex::PokemonType::Fire;
                match (fire, move_def.flags.contact) {
                    (true, true) | (false, false) => None,
                    (true, false) => Some(8192),
                    (false, true) => Some(2048),
                }
            }
        }
    }
}

/// The multiplier of an ability's boost.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoostModifier {
    /// 4096-based.
    Fixed(u32),
    /// Transistor's, by generation (`DamageRules::transistor_boost`).
    Transistor,
    /// Supreme Overlord's, by the Pokémon fallen when the holder came in
    /// (`AbilityState::fallen`, `FALLEN_ALLIES_BOOST`); none fallen, no boost.
    FallenAllies,
    /// Rivalry: ×1.25 against the same gender, ×0.75 against the other.
    Rivalry,
}

/// Showdown `onModifyWeight`: the weight times `factor`, truncated, in priority order (an
/// ability before an item on a tie).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WeightModifier {
    pub priority: i16,
    pub factor: crate::rules::Fraction,
}

/// Showdown `onModifyMove` editing the holder's move as it starts, as data (applied by
/// `engine::modified_move`, which the replay shares).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MoveEdit {
    /// `move.ignoreEvasion` (Keen Eye from Gen 6, Illuminate and Mind's Eye in Gen 9).
    pub ignore_evasion: bool,
    /// `move.ignoreImmunity` for a Normal or Fighting move (Scrappy, Mind's Eye): Ghost types
    /// take it.
    pub normal_fighting_ignore_immunity: bool,
    /// The move loses `contact` (Long Reach).
    pub no_contact: bool,
    /// `move.tracksTarget` (Propeller Tail, Stalwart): no redirection.
    pub tracks_target: bool,
    /// A contact move loses `protect` (Unseen Fist).
    pub contact_ignores_protect: bool,
    /// A multi-hit range strikes its maximum, and no hit after the first checks accuracy again
    /// (Skill Link).
    pub max_hits: bool,
    /// A move with secondaries loses them and its own `self` (`MoveFlags::sheer_force`; Sheer
    /// Force). `selfBoost` stays.
    pub sheer_force: bool,
    /// A damaging move without a flinch secondary gains one with this percent chance (Stench,
    /// `onModifyMovePriority` -1: after the other edits, appended to the secondaries).
    pub flinch_chance: Option<u8>,
    /// `move.ignoreAbility` (Mold Breaker, Teravolt, Turboblaze): while the move is used the
    /// other Pokémon's breakable abilities do nothing (`engine::suppressing_ability`).
    pub ignores_abilities: bool,
    /// `move.ignoreAbility` for a status move only (Mycelium Might).
    pub status_ignores_abilities: bool,
}

/// Which attacking stat an `offense_boost` modifies: Showdown runs `ModifyAtk` for a physical
/// move and `ModifySpA` for a special one, and an ability declares one handler or both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OffenseStats {
    /// `onModifyAtk` only (Guts).
    Attack,
    /// `onModifySpA` only (Plus, Minus).
    SpecialAttack,
    /// `onModifyAtk` and `onModifySpA` (Steelworker, Defeatist, Gen 5+ Blaze).
    Both,
}

/// Showdown `onModifyAtk` / `onModifySpA` as data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OffenseBoost {
    pub stats: OffenseStats,
    pub boost: AbilityBoost,
}

impl OffenseBoost {
    /// The boost's modifier for `move_def` used by `holder` against `opponent`, when its stat
    /// is the one the move attacks with and the boost applies.
    pub fn modifier_for(
        &self,
        state: &crate::state::BattleState,
        rules: &crate::rules::ResolvedRules,
        holder: PokemonId,
        opponent: PokemonId,
        move_def: &crate::dex::ResolvedMove,
    ) -> Option<u32> {
        let covered = match self.stats {
            OffenseStats::Attack => move_def.category == crate::dex::MoveCategory::Physical,
            OffenseStats::SpecialAttack => move_def.category == crate::dex::MoveCategory::Special,
            OffenseStats::Both => true,
        };
        covered
            .then(|| {
                self.boost
                    .modifier_for(state, rules, holder, opponent, move_def)
            })
            .flatten()
    }

    /// The handler's priority: the boost's own, or the generation's for Plus / Minus.
    pub fn priority(&self, rules: &crate::rules::ResolvedRules) -> i16 {
        match self.boost.when {
            BoostWhen::PlusMinus { .. } => rules.damage.plus_minus_priority,
            _ => self.boost.priority,
        }
    }
}

/// An ability's boost as data: `onBasePower` (a BasePower chain participant) or `onModifyAtk`
/// with `onModifySpA` (the attacking stat's chain), at Showdown's priority.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AbilityBoost {
    pub when: BoostWhen,
    pub modifier: BoostModifier,
    pub priority: i16,
}

impl AbilityBoost {
    /// The boost's 4096-based modifier for `move_def` when it applies; `holder` has the
    /// ability, `opponent` is the Pokémon on the other end of the move (the target for the
    /// user's boosts, the user for the target's).
    pub fn modifier_for(
        &self,
        state: &crate::state::BattleState,
        rules: &crate::rules::ResolvedRules,
        holder: PokemonId,
        opponent: PokemonId,
        move_def: &crate::dex::ResolvedMove,
    ) -> Option<u32> {
        let flags = move_def.flags;
        let applies = match self.when {
            BoostWhen::Flag(MoveFlag::Punch) => flags.punch,
            BoostWhen::Flag(MoveFlag::Bite) => flags.bite,
            BoostWhen::Flag(MoveFlag::Pulse) => flags.pulse,
            BoostWhen::Flag(MoveFlag::Slicing) => flags.slicing,
            BoostWhen::Flag(MoveFlag::Contact) => flags.contact,
            BoostWhen::Flag(MoveFlag::Sound) => flags.sound,
            BoostWhen::Recoil => {
                matches!(move_def.recoil, Some(crate::dex::Recoil::Dealt(_)))
                    || move_def.behavior.crash_damage
            }
            BoostWhen::MoveType(move_type) => move_def.move_type == move_type,
            BoostWhen::MoveTypeInAPinch(move_type) => {
                move_def.move_type == move_type
                    && state
                        .pokemon(holder)
                        .is_some_and(|p| u32::from(p.hp) * 3 <= u32::from(p.max_hp))
            }
            BoostWhen::HolderStatused => state.pokemon(holder).is_some_and(|p| p.status.is_some()),
            BoostWhen::HolderAtHalfHp => state
                .pokemon(holder)
                .is_some_and(|p| u32::from(p.hp) * 2 <= u32::from(p.max_hp)),
            BoostWhen::PoisonedAndPhysical => {
                move_def.category == crate::dex::MoveCategory::Physical
                    && state.pokemon(holder).is_some_and(|p| {
                        p.has_status(NonVolatileStatus::Poison)
                            || p.has_status(NonVolatileStatus::Toxic)
                    })
            }
            BoostWhen::BurnedAndSpecial => {
                move_def.category == crate::dex::MoveCategory::Special
                    && state
                        .pokemon(holder)
                        .is_some_and(|p| p.has_status(NonVolatileStatus::Burn))
            }
            BoostWhen::WeatherAndTypes(weather, types) => {
                crate::engine::field_weather(state, rules) == Some(weather)
                    && types.contains(&move_def.move_type)
            }
            BoostWhen::MoveTypes(types) => types.contains(&move_def.move_type),
            BoostWhen::OpponentEnteredThisTurn => {
                state.pokemon(opponent).is_some_and(|p| p.active_turns == 0)
            }
            BoostWhen::Weather(weather) => {
                crate::engine::weather_for(state, rules, holder) == Some(weather)
            }
            BoostWhen::PlusMinus { other } => {
                use crate::rules::PlusMinusPartners;
                let rule = rules.damage.plus_minus;
                let side = state.pokemon(holder).map(|p| p.side);
                state
                    .sides
                    .iter()
                    .flat_map(|s| {
                        // Gen 3: whoever holds a slot, fainted or not — pokeemerald's
                        // `ABILITY_ON_FIELD2` reads the abilities of `gBattleMons`, which a faint
                        // leaves until a replacement comes (the oracle's Gen 3 damage:
                        // `getAllActive(true)`, issues.md I218). Gen 4+ `allies()` goes by HP
                        // (R-M8-107).
                        s.active
                            .iter()
                            .zip(&s.fallen)
                            .filter_map(|(active, fallen)| {
                                active.or_else(|| {
                                    (rule == PlusMinusPartners::AnyActiveOpposite)
                                        .then_some(*fallen)
                                        .flatten()
                                })
                            })
                    })
                    .filter(|id| *id != holder)
                    .filter(|id| {
                        rule == PlusMinusPartners::AnyActiveOpposite
                            || state.pokemon(*id).is_some_and(|p| !p.is_fainted())
                    })
                    .filter_map(|id| state.pokemon(id))
                    .filter(|p| {
                        rule == PlusMinusPartners::AnyActiveOpposite || Some(p.side) == side
                    })
                    .any(|p| {
                        let partner = crate::engine::ability_active(state, rules, p);
                        partner == Some(other)
                            || (rule == PlusMinusPartners::AlliesEither
                                && matches!(partner, Some(AbilityId::PLUS | AbilityId::MINUS)))
                    })
            }
            BoostWhen::SheerForce => move_def.flags.sheer_force || move_def.flags.sheer_force_boost,
            BoostWhen::SlowStart => {
                let category = if rules.damage.slow_start_reads_data_category {
                    move_def.data_category
                } else {
                    move_def.category
                };
                category == crate::dex::MoveCategory::Physical && slow_start_running(state, holder)
            }
            BoostWhen::BothGendered => state
                .pokemon(holder)
                .zip(state.pokemon(opponent))
                .is_some_and(|(holder, opponent)| holder.gender.both_gendered(opponent.gender)),
            BoostWhen::Always => true,
            BoostWhen::Terrain(terrain) => state.field.terrain.map(|t| t.kind) == Some(terrain),
            BoostWhen::MovesLast => state
                .sides
                .iter()
                .flat_map(|side| side.active.iter().flatten().copied())
                .filter(|id| *id != holder && state.pokemon(*id).is_some_and(|p| !p.is_fainted()))
                .all(|id| !state.will_move(id)),
        };
        if !applies {
            return None;
        }
        match self.modifier {
            BoostModifier::Fixed(modifier) => Some(modifier),
            BoostModifier::Transistor => Some(rules.damage.transistor_boost),
            BoostModifier::FallenAllies => state
                .pokemon(holder)
                .map(|p| usize::from(p.ability_state.fallen))
                .filter(|fallen| *fallen > 0)
                .map(|fallen| FALLEN_ALLIES_BOOST[fallen]),
            BoostModifier::Rivalry => {
                let same = state.pokemon(holder).map(|p| p.gender)
                    == state.pokemon(opponent).map(|p| p.gender);
                Some(if same { 5120 } else { 3072 })
            }
        }
    }
}
/// Dark Aura / Fairy Aura's BasePower modifier ([5448, 4096]).
pub const AURA_BOOST: u32 = 5448;
/// The auras' modifier while an Aura Break is active ([3072, 4096]).
pub const AURA_BROKEN: u32 = 3072;
/// The Ruin abilities' stat modifier (`chainModify(0.75)`).
pub const RUIN: u32 = 3072;
/// Whether `holder`'s Slow Start is still counting down.
fn slow_start_running(state: &crate::state::BattleState, holder: PokemonId) -> bool {
    state
        .pokemon(holder)
        .is_some_and(|p| p.ability_state.slow_start > 0)
}

/// Supreme Overlord's BasePower modifier by the Pokémon fallen (at most 5).
pub const FALLEN_ALLIES_BOOST: [u32; 6] = [4096, 4506, 4915, 5325, 5734, 6144];
