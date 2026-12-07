//! The handler types the behaviors share and a residual participant.

use crate::engine::BattleContext;
use crate::ids::PokemonId;
use crate::rules::ResidualKind;

/// An ability or item's part in the end-of-turn residual schedule (Leftovers, Shed Skin).
/// Showdown: `onResidual`.
pub type ResidualHandler = for<'a> fn(&mut BattleContext<'a>, PokemonId);

/// An ability or item reacting to its holder entering or leaving the field (Intimidate,
/// Natural Cure, a Choice item clearing its lock).
/// Showdown: `onStart` (entering), `onSwitchOut` (leaving).
pub type SwitchHandler = for<'a> fn(&mut BattleContext<'a>, PokemonId);

/// An ability or item that takes part in the end-of-turn residual schedule; `kind` looks up
/// the generation's order key (ROADMAP §7.3).
#[derive(Clone, Copy)]
pub struct ResidualParticipant {
    pub kind: ResidualKind,
    pub handler: ResidualHandler,
}
