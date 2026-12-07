//! `ResolvedRules`: a battle's rules resolved once, and the view effects read of them
//! (`EffectRules`).

use crate::spec::{BattleMode, FormatId, Generation};

use super::format::{BattleClauses, HpReport, MaybeTrappedBy};
use super::generation::{
    ActionOrderRules, ConditionRules, DamageRules, FaintRules, HitRules, ResidualRules, StatRules,
    StatusRules, TwoTurnRules, WeatherRules,
};
use super::mechanics::SpecialMechanics;
use super::targeting::TargetingRules;
use super::topology::BattleTopology;
use super::type_chart::TypeChart;
use super::update::UpdateRules;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RulesFingerprint(pub String);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedRules {
    pub(crate) generation: Generation,
    pub(crate) mode: BattleMode,
    pub(crate) format: FormatId,
    pub(crate) topology: BattleTopology,
    pub(crate) targeting: TargetingRules,
    pub(crate) action_order: ActionOrderRules,
    pub(crate) damage: DamageRules,
    pub(crate) stats: StatRules,
    pub(crate) status: StatusRules,
    pub(crate) conditions: ConditionRules,
    pub(crate) hits: HitRules,
    pub(crate) residual: ResidualRules,
    pub(crate) faint: FaintRules,
    pub(crate) update: UpdateRules,
    pub(crate) two_turn: TwoTurnRules,
    pub(crate) weather: WeatherRules,
    pub(crate) type_chart: TypeChart,
    pub(crate) special: SpecialMechanics,
    pub(crate) clauses: BattleClauses,
    pub(crate) hp_report: HpReport,
    pub(crate) maybe_trapped_by: MaybeTrappedBy,
    pub(crate) fingerprint: RulesFingerprint,
}

impl ResolvedRules {
    /// The effect-facing view (no generation).
    pub const fn for_effects(&self) -> EffectRules<'_> {
        EffectRules::new(self)
    }

    pub const fn generation(&self) -> Generation {
        self.generation
    }
    pub const fn mode(&self) -> BattleMode {
        self.mode
    }
    pub fn format(&self) -> &FormatId {
        &self.format
    }
    pub fn topology(&self) -> &BattleTopology {
        &self.topology
    }
    pub fn targeting(&self) -> &TargetingRules {
        &self.targeting
    }
    pub const fn action_order(&self) -> ActionOrderRules {
        self.action_order
    }
    pub const fn damage(&self) -> DamageRules {
        self.damage
    }
    pub const fn stats(&self) -> StatRules {
        self.stats
    }
    pub const fn status(&self) -> StatusRules {
        self.status
    }
    pub const fn conditions(&self) -> ConditionRules {
        self.conditions
    }
    pub const fn hits(&self) -> HitRules {
        self.hits
    }
    pub const fn residual(&self) -> ResidualRules {
        self.residual
    }
    pub const fn faint(&self) -> FaintRules {
        self.faint
    }
    pub const fn update(&self) -> UpdateRules {
        self.update
    }
    pub const fn two_turn(&self) -> TwoTurnRules {
        self.two_turn
    }
    pub const fn weather(&self) -> WeatherRules {
        self.weather
    }
    pub fn type_chart(&self) -> &TypeChart {
        &self.type_chart
    }
    pub const fn special(&self) -> SpecialMechanics {
        self.special
    }
    pub const fn clauses(&self) -> BattleClauses {
        self.clauses
    }
    pub fn fingerprint(&self) -> &RulesFingerprint {
        &self.fingerprint
    }
}

/// The rules an effect (an ability, item or move handler) is allowed to see: every generation-resolved
/// table, but neither the generation nor the battle mode. Generation differences must be
/// expressed as table values (DESIGN.md §31), never as `if generation` inside an effect, and
/// singles / doubles differences through the topology, never as `if doubles`; this view makes
/// both unrepresentable rather than a convention.
#[derive(Clone, Copy)]
pub struct EffectRules<'a> {
    pub(super) inner: &'a ResolvedRules,
}

impl<'a> EffectRules<'a> {
    pub(crate) const fn new(inner: &'a ResolvedRules) -> Self {
        Self { inner }
    }
    pub fn topology(&self) -> &'a BattleTopology {
        &self.inner.topology
    }
    pub const fn action_order(&self) -> ActionOrderRules {
        self.inner.action_order
    }
    pub const fn damage(&self) -> DamageRules {
        self.inner.damage
    }
    pub const fn stats(&self) -> StatRules {
        self.inner.stats
    }
    pub const fn status(&self) -> StatusRules {
        self.inner.status
    }
    pub const fn conditions(&self) -> ConditionRules {
        self.inner.conditions
    }
    pub const fn hits(&self) -> HitRules {
        self.inner.hits
    }
    pub const fn residual(&self) -> ResidualRules {
        self.inner.residual
    }
    pub const fn faint(&self) -> FaintRules {
        self.inner.faint
    }
    pub const fn update(&self) -> UpdateRules {
        self.inner.update
    }
    pub const fn two_turn(&self) -> TwoTurnRules {
        self.inner.two_turn
    }
    pub const fn weather(&self) -> WeatherRules {
        self.inner.weather
    }
    pub fn type_chart(&self) -> &'a TypeChart {
        &self.inner.type_chart
    }
}
