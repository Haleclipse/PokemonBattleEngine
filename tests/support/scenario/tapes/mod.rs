//! The other random plans: the entrants' and the leads' (Frisk, Forewarn, Trace, speed ties), the
//! residual's, a revival's, the moves with their own draws (Psywave, Present, Acupressure,
//! Conversion, Moody).

mod entrants;
mod own_draws;
mod replacements;
mod residual;
mod ties;

pub(in crate::support::scenario) use entrants::{
    entrant_ability_tape, entrants, forewarn_pick, forewarns, frisk_order, handed_over_frisk_draws,
    lead_ability_tape, traces,
};
pub(in crate::support::scenario) use own_draws::{
    acupressure_tape, behind_substitute, called_z_variants, conversion_tape, drawn_value,
    labelled_stat, moody_tape, present_bands, psywave_roll,
};
pub(in crate::support::scenario) use replacements::{
    answer_revive, parse_replacement, revive_answer, reviving_slot,
};
pub(in crate::support::scenario) use residual::{
    entry_berry_durations, outside_berry_confusion_hints, residual_end_berry_tape, residual_tape,
};
pub(in crate::support::scenario) use ties::{
    entry_tie_tape, lead_tie_tape, replacement_tie_tape, residual_tie_tapes,
};
