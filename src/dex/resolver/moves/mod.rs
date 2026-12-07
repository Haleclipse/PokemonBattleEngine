//! Moves: the typed move model, its generation's behavior and its support classification
//! (DESIGN.md §22.6-22.8, §25.1, §27.2).

mod effect_tables;
mod gimmicks;
mod resolve;

pub(in crate::dex::resolver) use resolve::resolve_move;
