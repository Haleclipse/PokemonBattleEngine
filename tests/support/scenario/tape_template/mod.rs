//! The random plan of one action (`tape_template`): every draw it makes, in the engine's order,
//! read off the oracle's log.

mod after_move;
mod before_move;
mod durations;
mod frames;
mod hit;
mod move_steps;
mod reactions;
mod rolls;
mod sequence;
mod template;

pub(in crate::support::scenario) use after_move::{berry_decision, berry_draws_after_drag};
pub(in crate::support::scenario) use durations::{
    MissedTick, bide_duration_hint, bides_left_unticked, bind_duration_hint, binding_lock_hint,
    confusion_duration_hint, confusion_hint_after, gen1_disable_hint, rampage_length_hint,
    sleep_duration_hint, sleep_steps, timed_duration_hint, timed_volatiles_left_unticked,
    uproar_turns_hint,
};
pub(crate) use frames::status_id;
pub(in crate::support::scenario) use frames::{
    attribute_frame_rage, compare_frame, damages_in, frame_diffs, frame_pokemon,
    frame_substitute_hp, residual_substitute_strike, substitute_hint, substitute_hp,
};
pub(in crate::support::scenario) use hit::stat_changed;
pub(in crate::support::scenario) use rolls::{
    RollScore, RollSearch, ShownHolds, TurnRetry, is_open_optional_roll, open_psywave_level,
};
pub(in crate::support::scenario) use template::tape_template;
