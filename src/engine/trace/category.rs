//! What a trace keeps (DESIGN.md §47.0 item 5): each event's category, the filter over
//! them and the modes.

use super::event::TraceEvent;

impl TraceEvent {
    /// The event's category, for a filtered trace (DESIGN.md §47.0 item 5). Exhaustive: an event
    /// added later is filed here first.
    pub fn category(&self) -> TraceCategory {
        match self {
            Self::TurnStarted { .. }
            | Self::ActionOrderResolved { .. }
            | Self::ActionQueueReordered { .. }
            | Self::QueueChangeRequested { .. }
            | Self::ActionsCancelledByFaint { .. }
            | Self::PhaseChanged { .. }
            | Self::Upkeep
            | Self::BeforeMoveResolved { .. }
            | Self::ResidualEffect { .. } => TraceCategory::Flow,
            Self::SwitchInTiesDrawn { .. }
            | Self::ReplacementTiesDrawn { .. }
            | Self::AccuracyChecked { .. }
            | Self::CriticalChecked { .. }
            | Self::SecondaryEffectRolled { .. }
            | Self::ContactReactionChecked { .. }
            | Self::ShedSkinChecked { .. }
            | Self::MultiHitResolved { .. }
            | Self::ProtectChecked { .. } => TraceCategory::Check,
            Self::TargetsResolved { .. }
            | Self::AccuracyResolved { .. }
            | Self::OffensiveStatResolved { .. }
            | Self::DefensiveStatResolved { .. }
            | Self::ModifierApplied { .. }
            | Self::WeatherModifierResolved { .. }
            | Self::StabResolved { .. }
            | Self::TypeEffectivenessResolved { .. }
            | Self::DamageCalculated { .. } => TraceCategory::Calculation,
            Self::HitsCounted { .. }
            | Self::OutOfReach { .. }
            | Self::VolatileActivated { .. }
            | Self::OneHitKnockOut { .. }
            | Self::PerishCounted { .. }
            | Self::FieldConditionActivated { .. }
            | Self::SideConditionActivated { .. }
            | Self::MoveActivated { .. }
            | Self::MagnitudeDrawn { .. }
            | Self::ProtectionLifted { .. }
            | Self::TerrainActivated { .. }
            | Self::AbilityActivated { .. }
            | Self::AbilityAtWork { .. }
            | Self::AbilityChanged { .. }
            | Self::IllusionEnded { .. }
            | Self::Transformed { .. }
            | Self::FormeChanged { .. }
            | Self::AbilitiesSwapped { .. }
            | Self::ItemActivated { .. }
            | Self::MechanicActivated { .. }
            | Self::DynamaxStarted { .. }
            | Self::DynamaxEnded { .. }
            | Self::ProtectBroken { .. }
            | Self::ZPower { .. }
            | Self::Terastallized { .. }
            | Self::MovesWhileAsleep { .. }
            | Self::MoveOverridden { .. }
            | Self::MoveReflected { .. }
            | Self::Instructed { .. }
            | Self::FormeRegressed { .. }
            | Self::MegaEvolved { .. }
            | Self::DancerActivated { .. }
            | Self::PledgeWaiting { .. }
            | Self::PledgeCombined { .. }
            | Self::PositionsSwapped { .. }
            | Self::MoveSlotsRewritten { .. }
            | Self::MoveSnatched { .. }
            | Self::MovedWithoutPp { .. }
            | Self::MoveForewarned { .. }
            | Self::MoveUsed { .. }
            | Self::PpSpent { .. }
            | Self::TypesChanged { .. }
            | Self::TypeAdded { .. }
            | Self::PpRestored { .. }
            | Self::PpReduced { .. }
            | Self::TargetRedirected { .. }
            | Self::MoveFailed { .. }
            | Self::ChargeStarted { .. }
            | Self::ChargeReleased { .. }
            | Self::FutureAttackForeseen { .. }
            | Self::FutureAttackStruck { .. }
            | Self::ChargeSkipped { .. }
            | Self::SemiInvulnerableDodged { .. }
            | Self::HitBlocked { .. }
            | Self::DamageApplied { .. }
            | Self::HealApplied { .. }
            | Self::HpSet { .. }
            | Self::HpCostPaid { .. }
            | Self::SubstituteDamaged { .. }
            | Self::StatChanged { .. }
            | Self::StatChangeModified { .. }
            | Self::StatChangeBlocked { .. }
            | Self::DamageReduced { .. }
            | Self::DamagePrevented { .. }
            | Self::ItemConsumed { .. }
            | Self::ItemTaken { .. }
            | Self::ItemReceived { .. }
            | Self::ItemRevealed { .. }
            | Self::ItemAnnounced { .. }
            | Self::ItemSwappedAway { .. }
            | Self::ItemEaten { .. }
            | Self::ItemRestored { .. }
            | Self::StatusApplied { .. }
            | Self::StatusBlocked { .. }
            | Self::VolatileBlocked { .. }
            | Self::SecondaryEffectApplied { .. }
            | Self::StatusCured { .. }
            | Self::ConfusionSelfHit { .. }
            | Self::StatusResidual { .. }
            | Self::SideConditionLayered { .. }
            | Self::VolatileStarted { .. }
            | Self::VolatileEnded { .. }
            | Self::SideConditionStarted { .. }
            | Self::SideConditionEnded { .. }
            | Self::SideConditionsSwapped
            | Self::PassedOn { .. }
            | Self::Revived { .. }
            | Self::FaintedDirectly { .. }
            | Self::MoveCancelled { .. }
            | Self::FieldConditionStarted { .. }
            | Self::FieldConditionEnded { .. }
            | Self::WeatherChanged { .. }
            | Self::WeatherUpkeep { .. }
            | Self::WeatherDamage { .. }
            | Self::WeatherImmune { .. }
            | Self::TerrainChanged { .. }
            | Self::EntryHazardTriggered { .. }
            | Self::DragOutRequested { .. }
            | Self::DragOutBlocked { .. }
            | Self::DraggedOut { .. }
            | Self::SwitchOutRequested { .. }
            | Self::Switched { .. }
            | Self::LeadSentOut { .. }
            | Self::LeftTheField { .. }
            | Self::Fainted { .. }
            | Self::BattleEndedByRule { .. }
            | Self::BattleFinished { .. } => TraceCategory::Outcome,
        }
    }
}

/// What kind of thing a trace event tells (DESIGN.md §47.0 item 5): how the turn ran (`Flow`),
/// what happened in the battle (`Outcome`), a chance and how it fell (`Check`), the values behind
/// an outcome (`Calculation`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TraceCategory {
    /// Turns, phases, the order of actions, the queue's changes, BeforeMove's verdicts, the
    /// residual's schedule.
    Flow,
    /// What happened: moves used, damage and healing, statuses, stat stages, switches, faints,
    /// the field — the battle as its players see it.
    Outcome,
    /// A chance drawn and its result: accuracy, critical hits, secondaries, contact reactions,
    /// Shed Skin, Protect's chain, ties, a multi-hit move's count.
    Check,
    /// The values behind an outcome: the stats, modifiers, effectiveness and damage computed.
    Calculation,
}

/// The categories a filtered trace keeps.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct TraceFilter {
    kept: u8,
}

impl TraceFilter {
    /// Keeps nothing yet.
    pub const fn new() -> Self {
        Self { kept: 0 }
    }

    /// Keeps `category` too.
    pub const fn keep(self, category: TraceCategory) -> Self {
        Self {
            kept: self.kept | Self::bit(category),
        }
    }

    pub const fn keeps(self, category: TraceCategory) -> bool {
        self.kept & Self::bit(category) != 0
    }

    const fn bit(category: TraceCategory) -> u8 {
        match category {
            TraceCategory::Flow => 1,
            TraceCategory::Outcome => 2,
            TraceCategory::Check => 4,
            TraceCategory::Calculation => 8,
        }
    }
}

/// What a battle's trace keeps (DESIGN.md §47.0 item 5). The engine never reads its trace
/// (R-M10-2), so the mode changes what is recorded, never the battle.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum TraceMode {
    /// Every event (rule debugging, the replay against Showdown).
    #[default]
    Full,
    /// The events of the categories the filter keeps.
    Filtered(TraceFilter),
    /// Nothing (rollouts, search).
    Off,
}

impl TraceMode {
    /// Whether this mode keeps the events of `category`.
    pub const fn keeps(self, category: TraceCategory) -> bool {
        match self {
            Self::Full => true,
            Self::Filtered(filter) => filter.keeps(category),
            Self::Off => false,
        }
    }

    internal!(
        pub fn records(self, event: &TraceEvent) -> bool {
            self.keeps(event.category())
        }
    );
}
