pub mod abilities;
pub mod items;
pub mod moves;
mod registry;

pub use registry::BehaviorRegistry;
mod component;
mod handlers;
mod priority;

pub(crate) use component::{BehaviorComponent, covered_callbacks, restricted_to};
pub use handlers::{ResidualHandler, ResidualParticipant, SwitchHandler};
pub use priority::{FractionalPriority, PriorityBoost};
