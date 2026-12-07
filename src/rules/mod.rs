mod berries;
pub(crate) mod cartridge_damage;
mod curse;
mod faint_bonds;
mod field;
mod format;
mod fury_cutter;
mod future_attack;
mod generation;
mod hazards;
mod identify;
mod item_transfer;
mod kings_rock;
mod lock_on;
mod metronome;
mod pp;
mod rage;
mod rampage;
mod retaliation;
mod screens;
mod self_faint;
mod switching;
mod targeting;
mod terrain;
mod topology;
mod truant;
mod type_chart;
mod update;
mod uproar;

pub use berries::{BerryHeal, BerryRules, HpShare, MicleRules, StatusBerryTiming};
pub use cartridge_damage::{CartridgeProfile, CartridgeStep};
pub use curse::CurseRules;
pub use faint_bonds::FaintBondRules;
pub use field::FieldRules;
pub use format::{BattleClauses, FormatRules, HpReport, MaybeTrappedBy, MechanicPermissions};
pub use fury_cutter::{FuryCutterModel, FuryCutterRules};
pub use future_attack::{ForeseenRoll, FutureAttackRules};
pub use generation::EffectSporeRoll;
pub use generation::{
    AbilityChangeRules, AbilitySet, AccuracyOrder, ActionOrderRules, ActionOrderStrategy,
    AnySwitchInReach, BeatUpStyle, BellyDrumRule, CallRules, Camouflage, ChanceScale, ChargeModel,
    ConditionRules, Conversion, CrashDamage, CriticalTable, DamageAlgorithm, DamageBonusStage,
    DamageModifierKind, DamageRoundingPolicy, DamageRules, DefrostUser, DurationAdjust,
    DurationEffect, FaintRules, FaintTurnEffect, FlashFireBoost, FlashFireRules, FlowerGiftRules,
    Fraction, GenerationCapabilities, GenerationRules, HazeRules, HealAmount, HitRules,
    HitStepOrder, HpBands, LifeOrbSpares, LiquidOozeRules, MeFirstBoost, MirrorMoveSource,
    MirrorTables, OhkoLine, OhkoRules, ParalysisSpeedStage, PlusMinusPartners, PressurePaidFrom,
    ProtectStallRules, PsywaveDamage, QuashOrder, RechargeCheck, RecoilTiming, ResidualKind,
    ResidualRules, Rounding, SameWeatherMove, SemiInvulnerableKind, ShellBellCount,
    SpeciesItemStat, StageTable, StartNewAbility, StatRules, StatusResidualTiming, StatusRules,
    StockpileRule, SwitchInOrder, TargetHpPower, TeamCure, TeamCureRules, ThawOnHit, ThawTiming,
    TimedDuration, TimedVolatileRules, ToxicModel, TransformRules, TwoTurnRules, TypeItemStage,
    TypeLock, TypeRules, TypedSureHit, UNORDERED_SLOT_SUB_ORDER, UNORDERED_VOLATILE_SUB_ORDER,
    WeatherHealRules, WeatherRules,
};
pub use hazards::DefogRules;
pub use identify::{IdentifiedEvasion, IdentifyRules};
pub use item_transfer::ItemTransferRules;
pub use kings_rock::ItemFlinchRules;
pub use lock_on::{LockOnModel, LockOnRules};
pub use metronome::MetronomeRules;
pub use pp::{CalledMovePressure, MovesSlot, PpRules, PressureReach, SpiteAmount, SpiteRules};
pub use rage::{RageBuild, RageEnd, RageRules};
pub use rampage::{RampageCounter, RampageRules};
pub use retaliation::{BideRules, RetaliationRules};
pub use screens::{CrowdedSide, ScreenModel, ScreenRules, SideProtectionRules};
pub use self_faint::{SelfDestructTiming, SelfFaintRules, SlotHealRules};
pub use switching::{
    BINDING_LOCK_TURNS, BINDING_LOCK_WEIGHTS, GEN1_PARTIALLY_TRAPPED_TURNS, PursuitDestinyBond,
    PursuitRules, SwitchingRules,
};
pub use targeting::{
    DeclaredTarget, ResolvedTarget, ResolvedTargets, TargetError, TargetPattern, TargetingRules,
};
pub use terrain::TerrainRules;
pub use topology::{BattleTopology, MAX_POSITIONS, OnField, PositionSpec, Positions};
pub use truant::{TruantModel, TruantRules};
pub use type_chart::TypeChart;
pub use update::{MoveUpdates, UpdateRules};
pub use uproar::{UproarRules, UproarWake};
mod error;
mod mechanics;
mod resolved;
mod resolver;

pub use error::RuleError;
pub use mechanics::SpecialMechanics;
pub use resolved::{EffectRules, ResolvedRules, RulesFingerprint};
pub use resolver::RulesResolver;
