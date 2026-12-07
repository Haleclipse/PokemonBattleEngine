//! The trace (DESIGN.md §47.0): what the battle did, event by event, kept as its mode and
//! filter say, and what the events disclosed.

mod battle_trace;
mod category;
mod disclosure;
mod event;
mod reasons;

pub use battle_trace::BattleTrace;
pub use category::{TraceCategory, TraceFilter, TraceMode};
pub use event::TraceEvent;
pub use reasons::{
    AbilityChangeLine, BattleEndRule, CureReason, MoveFailReason, QueueReorderReason,
};
