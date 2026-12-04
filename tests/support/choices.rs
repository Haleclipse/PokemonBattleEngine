//! What the L1 tests' choice helpers share (DESIGN.md §48.5, R-M11-255): a helper that aims
//! every move at a Pokémon drops the target of a move that takes none — Showdown `chooseMove`
//! refuses one named for a spread, self or side move (`engine::choice_target`, `is_chosen`).
//! Included by path (`#[path = "support/choices.rs"] mod choices;`).
#![allow(dead_code)]

use pokemon_battle_engine::BattleEngine;
use pokemon_battle_engine::engine::{ActionChoice, SideChoice, choice_target};

/// `choice` with each move's target dropped where the move's choice names none.
pub fn named_only(engine: &BattleEngine, mut choice: SideChoice) -> SideChoice {
    let state = engine.state();
    for action in &mut choice.actions {
        let ActionChoice::Move {
            slot,
            target,
            mechanic,
        } = &mut action.action
        else {
            continue;
        };
        let Some(pokemon) = state.pokemon(action.actor) else {
            continue;
        };
        let Some(slot_state) = pokemon.move_slot(*slot) else {
            continue;
        };
        let Some(move_def) = engine.dex().move_by_id(slot_state.move_id) else {
            continue;
        };
        let pattern = choice_target(
            state,
            engine.rules(),
            engine.dex(),
            action.actor,
            move_def,
            slot_state.target,
            *mechanic,
        );
        if !pattern.is_chosen() {
            *target = None;
        }
    }
    choice
}
