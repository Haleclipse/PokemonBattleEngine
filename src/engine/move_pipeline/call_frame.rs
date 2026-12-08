//! `CallFrame`: a move another one called, and how deep calls may nest.

use crate::ids::MoveId;
use crate::state::CallSource;

/// A nested move's caller (Showdown `sourceEffect`): what asked for it (§42.1).
#[derive(Debug, Clone, Copy)]
pub(crate) struct CallFrame {
    pub(crate) source: CallSource,
    /// The move the action used, at the head of the chain (Gen 3's cartridge charges a called
    /// move's Pressure to its slot, `CalledMovePressure::TheActionsMove`); none for a move
    /// that comes outside the action (Dancer).
    pub(crate) action_move: Option<MoveId>,
}

/// How deep a chain of called moves may go (Metronome → Copycat → …): nothing in the games
/// reaches further, and a cycle would otherwise recurse forever.
pub(in crate::engine) const MAX_CALL_DEPTH: u8 = 16;
