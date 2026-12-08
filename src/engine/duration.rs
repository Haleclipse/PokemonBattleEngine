//! A timed volatile's duration as it starts (`duration_adjustment`).
use crate::ids::PokemonId;
use crate::rules::DurationAdjust;
use crate::state::BattleState;

/// A timed volatile's `onStart` adjustment for `target` right now (Showdown: `activeTurns`,
/// `queue.willMove`). Shared by the condition setters and the replay driver, which subtracts it
/// from a boundary frame to recover the rolled duration.
pub fn duration_adjustment(state: &BattleState, adjust: DurationAdjust, target: PokemonId) -> i16 {
    use crate::rules::DurationAdjust;
    let will_move = state.will_move(target);
    let settled = state.pokemon(target).is_some_and(|p| p.active_turns > 0);
    match adjust {
        DurationAdjust::None => 0,
        DurationAdjust::PlusIfActedAndSettled => i16::from(settled && !will_move),
        DurationAdjust::PlusIfWontMove => i16::from(!will_move),
        DurationAdjust::MinusIfWillMove => -i16::from(will_move),
    }
}
