//! A client's fold of the public events (DESIGN.md §48.4.5, E3): one observer's model of a
//! battle built from its copies of the events alone, which must equal the engine's view at every
//! request (`fold_diffs`). A difference is a public fact the events leave out or tell wrong, or
//! one the view reads from elsewhere.
//!
//! E3a folds what the views read off the battle itself — who stands where, the members seen,
//! species, level, gender, HP, a faint, status, stat stages, Terastallization, the side and
//! field conditions — as a spectator sees it, an Illusion's included (E3b). A Pokémon on the
//! field is the one at the position an event names (two shown as one stand apart); one off it,
//! the one with its id, as it was last seen.

mod diffs;
mod events;
mod fold_model;
mod member;
mod moves;

pub(crate) use diffs::compare_folds;
