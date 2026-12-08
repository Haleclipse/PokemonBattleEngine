//! The replay against the oracle (`replay_against_oracle`, `replay_pinned`): each boundary driven
//! (`drive_to_boundary`) and compared.

mod action;
mod action_plan;
mod action_search;
mod drive;
mod pinned;

pub use drive::REPLAY_CONTEXT;
// Some test binaries replay against the oracle (`support/mod.rs`).
#[allow(unused_imports)]
pub use pinned::replay_against_oracle;
