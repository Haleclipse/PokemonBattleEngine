//! Which trace events may show an observer something (`noted`): the log notes those as they are
//! pushed.

use crate::engine::{CanMoveResult, TraceEvent};
use crate::events::battle_event::Effectiveness;
use crate::state::{QueueRequest, SideConditionKind};

use super::reasons;

/// Whether `event` may show an observer something: the log notes it as it is pushed, the
/// renderer says what (`Renderer::render`). Exhaustive with it: an event noted here and rendered
/// as nothing is the renderer's choice, one rendered and not noted here a bug (checked in debug
/// builds).
pub(crate) fn noted(event: &TraceEvent) -> bool {
    matches!(
        event,
        TraceEvent::Upkeep
            | TraceEvent::BattleFinished { .. }
            | TraceEvent::MoveUsed { .. }
            | TraceEvent::BeforeMoveResolved {
                result: CanMoveResult::Blocked(_),
                ..
            }
            | TraceEvent::MoveFailed { shown: true, .. }
            | TraceEvent::MovedWithoutPp { .. }
            | TraceEvent::ChargeStarted { .. }
            | TraceEvent::FutureAttackForeseen { .. }
            | TraceEvent::FutureAttackStruck { .. }
            | TraceEvent::HitBlocked { shown: true, .. }
            | TraceEvent::MoveForewarned {
                identified: true,
                ..
            }
            | TraceEvent::MoveSlotsRewritten { .. }
            | TraceEvent::MoveReflected { .. }
            | TraceEvent::TargetRedirected { .. }
            | TraceEvent::PpSpent { .. }
            | TraceEvent::PpRestored { .. }
            | TraceEvent::PpReduced { .. }
            | TraceEvent::LeadSentOut { .. }
            | TraceEvent::Switched { .. }
            | TraceEvent::DraggedOut { .. }
            | TraceEvent::LeftTheField { .. }
            | TraceEvent::Fainted { .. }
            | TraceEvent::Revived { .. }
            | TraceEvent::IllusionEnded { .. }
            | TraceEvent::PositionsSwapped { .. }
            | TraceEvent::DamageApplied { .. }
            | TraceEvent::HpCostPaid { .. }
            | TraceEvent::HealApplied { .. }
            | TraceEvent::HpSet { .. }
            | TraceEvent::DynamaxStarted { .. }
            | TraceEvent::DynamaxEnded { .. }
            | TraceEvent::StatusApplied { .. }
            | TraceEvent::StatusCured { .. }
            | TraceEvent::StatChanged { .. }
            | TraceEvent::StatChangeBlocked {
                shown_by: Some(_),
                ..
            }
            | TraceEvent::StatusBlocked {
                shown_by: Some(_),
                ..
            }
            | TraceEvent::VolatileBlocked { .. }
            | TraceEvent::TypesChanged { .. }
            | TraceEvent::TypeAdded { .. }
            | TraceEvent::VolatileStarted { .. }
            | TraceEvent::VolatileEnded { .. }
            | TraceEvent::PassedOn { .. }
            | TraceEvent::DamageReduced { .. }
            | TraceEvent::DragOutBlocked { .. }
            | TraceEvent::Transformed { .. }
            | TraceEvent::FormeChanged { .. }
            | TraceEvent::FormeRegressed { .. }
            | TraceEvent::MegaEvolved { .. }
            | TraceEvent::Terastallized { .. }
            | TraceEvent::ZPower { .. }
            | TraceEvent::AbilityActivated { .. }
            | TraceEvent::DancerActivated { .. }
            | TraceEvent::AbilityChanged { .. }
            | TraceEvent::AbilitiesSwapped { .. }
            | TraceEvent::ItemActivated { .. }
            | TraceEvent::ItemRevealed { .. }
            | TraceEvent::ItemAnnounced { .. }
            | TraceEvent::ItemRestored { .. }
            | TraceEvent::ItemReceived { .. }
            | TraceEvent::ItemConsumed { .. }
            | TraceEvent::ItemEaten { .. }
            | TraceEvent::ItemTaken { .. }
            | TraceEvent::ItemSwappedAway { .. }
            | TraceEvent::WeatherChanged { .. }
            | TraceEvent::WeatherUpkeep { .. }
            | TraceEvent::TerrainChanged { .. }
            | TraceEvent::FieldConditionStarted { .. }
            | TraceEvent::FieldConditionEnded { .. }
            | TraceEvent::SideConditionStarted { .. }
            | TraceEvent::SideConditionLayered { .. }
            | TraceEvent::SideConditionEnded { .. }
            | TraceEvent::SideConditionsSwapped
            | TraceEvent::AccuracyChecked {
                hit: false,
                shown: true,
                ..
            }
            | TraceEvent::SemiInvulnerableDodged { shown: true, .. }
            | TraceEvent::OutOfReach { .. }
            | TraceEvent::HitsCounted { .. }
            | TraceEvent::SubstituteDamaged { .. }
            | TraceEvent::VolatileActivated { .. }
            | TraceEvent::OneHitKnockOut { .. }
            | TraceEvent::PerishCounted { .. }
            | TraceEvent::FieldConditionActivated { .. }
            | TraceEvent::SideConditionActivated { .. }
            | TraceEvent::MoveActivated { .. }
            | TraceEvent::MagnitudeDrawn { .. }
            | TraceEvent::ProtectionLifted { .. }
            | TraceEvent::TerrainActivated { .. }
            | TraceEvent::MovesWhileAsleep { .. }
            | TraceEvent::EntryHazardTriggered {
                kind: SideConditionKind::StickyWeb,
                ..
            }
            | TraceEvent::MoveSnatched { .. }
            | TraceEvent::Instructed { .. }
            | TraceEvent::PledgeWaiting { .. }
            | TraceEvent::PledgeCombined { .. }
            | TraceEvent::QueueChangeRequested {
                request: QueueRequest::Prioritize(_) | QueueRequest::Quash(_),
            }
    ) || matches!(
        event,
        TraceEvent::DamageCalculated { critical, type_effectiveness, shown: true, .. }
            if *critical || reasons::effectiveness(*type_effectiveness) != Effectiveness::Neutral
    )
}
