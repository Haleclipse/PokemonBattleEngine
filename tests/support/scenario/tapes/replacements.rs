//! A side's replacement answers: Showdown's `switch N`, Revival Blessing's revived Pokémon.

use pokemon_battle_engine::engine::{
    ForcedReplacement, ForcedSwitchChoice, ReplacementRequirement, ReviveChoice,
};
use pokemon_battle_engine::ids::{PokemonId, SideId};
use serde_json::Value;

use crate::support::scenario::model::{Compiled, flush_trace, switch_index, take_switch_target};
use crate::support::scenario::plan::restore_with_tape;
use crate::support::scenario::tapes::entrants::trace_tape;
use crate::support::scenario::{entrants, traces};

/// The slot of the Pokémon whose Revival Blessing waits for an answer (its side's
/// `reviving`), in its side's slot order.
pub(in crate::support::scenario) fn reviving_slot(
    compiled: &Compiled,
    user: PokemonId,
) -> Option<usize> {
    let position = compiled
        .engine
        .state()
        .active_position(user, compiled.rules.topology())?;
    compiled
        .rules
        .topology()
        .spec(position)
        .map(|spec| usize::from(spec.slot))
}

/// The Pokémon a side's entry names for its Revival Blessing (`switch N`): the part for the
/// reviving user's slot — Showdown's request gives one part per slot, `pass` for one it does
/// not ask (R-M8-171) — else the first `switch`.
pub(in crate::support::scenario) fn revive_answer(
    compiled: &Compiled,
    side: SideId,
    text: Option<&str>,
) -> Option<String> {
    let parts: Vec<&str> = text?.split(',').map(str::trim).collect();
    let slot = compiled
        .engine
        .state()
        .side(side)
        .reviving
        .and_then(|user| reviving_slot(compiled, user));
    slot.and_then(|slot| parts.get(slot))
        .and_then(|part| part.strip_prefix("switch "))
        .or_else(|| parts.iter().find_map(|part| part.strip_prefix("switch ")))
        .map(|named| named.trim().to_string())
}

/// Answers a side's Revival Blessing with the Pokémon `named` (`switch N`'s target): its party
/// index names it, no swap follows. A revived Pokémon that goes back into its slot at once (Gen
/// 8+'s re-sort) runs its switch-in there: a Trace holder draws its foe (probed: who came in;
/// DESIGN.md R263).
pub(in crate::support::scenario) fn answer_revive(
    compiled: &mut Compiled,
    side: SideId,
    named: &str,
    oracle_frame: &Value,
) -> Result<pokemon_battle_engine::engine::TurnResult, pokemon_battle_engine::engine::BattleError> {
    let n = switch_index(compiled, side, named.trim());
    let pokemon = compiled.party[side.index()][n - 1];
    if traces(oracle_frame) {
        flush_trace(compiled);
        let snapshot = compiled.engine.snapshot();
        let trace_len = compiled.engine.trace().events().len();
        let mut probe = restore_with_tape(compiled, &snapshot, Vec::new());
        if probe.resolve_revive(ReviveChoice { side, pokemon }).is_ok() {
            let came_in = entrants(&probe.trace().events()[trace_len..]);
            let tape = trace_tape(
                compiled,
                compiled.engine.state(),
                probe.state(),
                &came_in,
                oracle_frame,
            );
            if !tape.is_empty() {
                compiled.engine = restore_with_tape(compiled, &snapshot, tape);
            }
        }
    }
    compiled
        .engine
        .resolve_revive(ReviveChoice { side, pokemon })
}

/// A replacement answer in Showdown choice syntax (`switch N`); a side that was not asked
/// sends nothing.
pub(in crate::support::scenario) fn parse_replacement(
    compiled: &mut Compiled,
    requirements: &[ReplacementRequirement],
    side: SideId,
    text: Option<&str>,
) -> ForcedSwitchChoice {
    // A Pokémon ordered out mid-turn (an Eject Pack's) whose own switch is still queued: the
    // replacement's `switchIn` cancels that switch (`queue.cancelAction(oldActive)`), so its swap
    // never happens. Undo it before `switch N` counts in Showdown's party (DESIGN.md R-M9-23).
    if let Some(requirement) = requirements.iter().find(|r| r.side == side) {
        for slot in &requirement.positions {
            let slot_index = compiled
                .rules
                .topology()
                .spec(slot.position)
                .map_or(0, |spec| usize::from(spec.slot));
            let leaving_alive = compiled
                .engine
                .state()
                .side(side)
                .active
                .get(slot_index)
                .copied()
                .flatten()
                .and_then(|id| compiled.engine.state().pokemon(id))
                .is_some_and(|pokemon| !pokemon.is_fainted());
            if !leaving_alive {
                continue;
            }
            while let Some(at) = compiled
                .pending_swaps
                .iter()
                .rposition(|&(s, a, _, _, _)| s == side.index() && a == slot_index)
            {
                let (_, a, b, _, made) = compiled.pending_swaps.remove(at);
                if made {
                    compiled.party[side.index()].swap(a, b);
                }
            }
        }
    }
    // `switch N[, switch M]`: one entry per slot that has to be filled, in slot order; `pass`
    // entries (Showdown's placeholder for slots that are not asked) are skipped.
    let switches: Vec<usize> = text
        .map(|t| {
            t.split(',')
                .map(str::trim)
                .filter(|part| !part.is_empty() && *part != "pass")
                .map(|part| {
                    let target = part
                        .strip_prefix("switch ")
                        .unwrap_or_else(|| panic!("unsupported replacement syntax: {part}"));
                    switch_index(compiled, side, target.trim())
                })
                .collect()
        })
        .unwrap_or_default();
    let mut replacements = Vec::new();
    if !switches.is_empty() {
        let requirement = requirements
            .iter()
            .find(|requirement| requirement.side == side)
            .expect("replacement requirement for the answering side");
        for (slot, n) in requirement.positions.iter().zip(switches) {
            let position = slot.position;
            let slot_index = compiled
                .rules
                .topology()
                .spec(position)
                .map_or(0, |spec| usize::from(spec.slot));
            replacements.push(ForcedReplacement {
                position,
                pokemon: take_switch_target(compiled, side, slot_index, n),
            });
        }
    }
    ForcedSwitchChoice { side, replacements }
}
