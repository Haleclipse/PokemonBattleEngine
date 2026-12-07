//! The scenario and its compiling into a battle; what the oracle's log tells of each action
//! (`ActionOracle`, `CalledMove` …).

mod berries;
mod called_draws;
mod choices;
mod compile;
mod oracle;
mod scenario;

pub use berries::BerryDraw;
pub(in crate::support::scenario) use berries::{
    BerryConfusionAt, CONFUSION_BERRIES, STATUS_CURING_BERRIES, berry_eaten, confusion_berry_eaten,
    flung, outside_berry_confusions,
};
pub(in crate::support::scenario) use called_draws::{
    UNNAMED_SOUND_MOVE, called_draw_choices, called_draws,
};
pub(in crate::support::scenario) use choices::{
    follow_drags, follow_position_swaps, label_to_id, parse_choice, residual_drag_tape,
    settle_party_swaps, switch_index, take_switch_target,
};
pub use compile::{Compiled, compile};
pub(in crate::support::scenario) use compile::{cut_log, flush_trace};
pub use oracle::{ActionOracle, CalledMove, Who};
pub(in crate::support::scenario) use oracle::{
    TRY_MOVE_STOPPERS, acts_on_its_own, called_outcomes, own_action_follows, sleeps_through,
};
pub use scenario::Scenario;
