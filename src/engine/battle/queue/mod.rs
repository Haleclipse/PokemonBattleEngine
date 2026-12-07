//! `BattleEngine`'s action queue (DESIGN.md §12): the turn's actions prepared and ordered —
//! priority, Quick Claw and Custap, speed ties drawn — the queue built and re-sorted, actions
//! moved up or back (Round, a Pledge, Shell Trap, Instruct, Quash) and taken one by one.

mod build;
mod pending;
mod priority;
mod reorder;
