//! `BattleEngine`'s switches (DESIGN.md §30.1): the switch-in stage — Showdown `runSwitch`, each
//! entrant's steps, the entry hazards — the switch out and its cleanup, a placement, the drags,
//! the leads.

mod hazards;
mod leads;
mod placement;
mod switch_in;
mod switch_out;
