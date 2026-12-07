//! A battle's public events (DESIGN.md §48.4): what happened, as each observer saw it — the
//! stream the views' states fold from. The engine renders them from the trace's events by the
//! views' rules (`render`), in order with what the battle discloses, when asked to
//! (`EventMode`).

mod batch;
mod battle_event;
mod log;
mod record;
mod render;
mod wire;

pub use batch::{EventBatch, EventBatchError, SeenEvent};
pub use battle_event::{
    BattleEvent, BlockReason, CantReason, Cause, Details, Effectiveness, FailReason, ItemLoss,
    Lasts, OwnMember, PokemonAt, PreviewSheet, SwitchKind, TurnOrder, VolatileKinds,
};
pub use record::{EventMode, EventRecord};

pub(crate) use log::EventLog;
