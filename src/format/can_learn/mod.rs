//! Move legality (M9.3, DESIGN.md §45.3): Showdown's `checkCanLearn` — the union of every way a
//! species (and its prevolutions) learns a move, intersected with the set's sources — with
//! `validateMoves`, the events (`validateSource`, `validateEvent`, `getEventOnlyData`) and the
//! learnset's family (`getFullLearnset`, `learnsetParent`, `eggMovesOnly`).
//!
//! First phase (§45.3): an egg move combination always has a father (`findEggMoveFathers`
//! answers yes), and no Pokémon comes from Pokémon GO; both seams are the same on Showdown's
//! side of the differential.

mod check;
mod eggs;
mod events;
mod family;
mod js;
mod moves;
