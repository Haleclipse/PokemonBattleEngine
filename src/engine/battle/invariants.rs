//! The checks a battle's state and a snapshot must pass before the engine takes them
//! (`validate_battle_invariants`, `validate_snapshot_integrity`).

use crate::dex::ResolvedDex;
use crate::engine::error::BattleInitError;
use crate::engine::execution::{BattleSnapshot, PendingExecution};
use crate::ids::SideId;
use crate::rules::ResolvedRules;
use crate::state::{BattlePhase, BattleState};

/// What holds at every moment a battle can be observed — after `create_new` and after every
/// call that advances it, so of every snapshot a battle takes (DESIGN.md §11.2): the state's
/// structure (slots, ids, teams, sides), the types a battle can make, and what the moment's
/// phase fixes (`phase_invariants`).
pub(super) fn validate_battle_invariants(
    rules: &ResolvedRules,
    dex: &ResolvedDex,
    state: &BattleState,
) -> Result<(), BattleInitError> {
    if rules.generation != dex.generation {
        return Err(BattleInitError::DexGenerationMismatch {
            rules: rules.generation,
            dex: dex.generation,
        });
    }

    let expected_slots = rules.topology.active_slots_per_side() as usize;
    for side in [SideId::P1, SideId::P2] {
        let side_state = state.side(side);
        if side_state.active.len() != expected_slots {
            return Err(BattleInitError::ActiveSlotCountMismatch {
                side,
                expected: expected_slots,
                actual: side_state.active.len(),
            });
        }
    }

    let mut seen_ids = Vec::new();
    for pokemon in state.all_pokemon() {
        // `???` is no generation's type to choose, but a battle makes it (Gen 4 Roost on a pure
        // Flying type, Burn Up), so a restored state may hold it.
        for pokemon_type in crate::engine::types_of(state, rules, pokemon).iter() {
            if pokemon_type != crate::dex::PokemonType::Typeless
                && !rules.type_chart.is_available(pokemon_type)
            {
                return Err(BattleInitError::UnavailablePokemonType {
                    pokemon: pokemon.id(),
                    pokemon_type,
                });
            }
        }
    }

    for pokemon in state.all_pokemon() {
        if seen_ids.contains(&pokemon.id()) {
            return Err(BattleInitError::DuplicatePokemonId(pokemon.id()));
        }
        seen_ids.push(pokemon.id());
    }

    let phase = phase_invariants(state.phase);
    for side in [SideId::P1, SideId::P2] {
        let side_state = state.side(side);
        let mut seen_team = Vec::new();
        for pokemon_id in &side_state.team {
            if seen_team.contains(pokemon_id) {
                return Err(BattleInitError::DuplicateTeamPokemon {
                    side,
                    pokemon: *pokemon_id,
                });
            }
            seen_team.push(*pokemon_id);

            let pokemon =
                state
                    .pokemon(*pokemon_id)
                    .ok_or(BattleInitError::UnknownTeamPokemon {
                        side,
                        pokemon: *pokemon_id,
                    })?;
            if pokemon.side != side {
                return Err(BattleInitError::PokemonSideMismatch {
                    pokemon: *pokemon_id,
                    expected: side,
                    actual: pokemon.side,
                });
            }
        }

        let mut seen_active = Vec::new();
        for pokemon_id in side_state.active.iter().flatten() {
            if seen_active.contains(pokemon_id) {
                return Err(BattleInitError::DuplicateActivePokemon {
                    side,
                    pokemon: *pokemon_id,
                });
            }
            seen_active.push(*pokemon_id);

            if !side_state.team.contains(pokemon_id) {
                return Err(BattleInitError::ActivePokemonNotOnTeam {
                    side,
                    pokemon: *pokemon_id,
                });
            }
            if phase.faints_resolved
                && state
                    .pokemon(*pokemon_id)
                    .is_some_and(|pokemon| pokemon.is_fainted())
            {
                return Err(BattleInitError::ActivePokemonFainted(*pokemon_id));
            }
        }
    }

    for pokemon in state.all_pokemon() {
        let assigned = [SideId::P1, SideId::P2]
            .into_iter()
            .any(|side| state.side(side).team.contains(&pokemon.id()));
        if !assigned {
            return Err(BattleInitError::UnassignedPokemon(pokemon.id()));
        }
    }

    Ok(())
}

/// What a phase fixes of the state at an observable moment (DESIGN.md §11.2).
struct PhaseInvariants {
    /// Every faint is resolved: a fainted Pokémon has left its slot (`resolve_faints` runs
    /// before an action, a turn's end or a replacement hands control back).
    faints_resolved: bool,
}

fn phase_invariants(phase: BattlePhase) -> PhaseInvariants {
    match phase {
        // The moments control comes back at: a turn's choices, a replacement or a revive asked
        // for, a step between two actions, the battle over. Each comes after the faints.
        BattlePhase::TurnChoice
        | BattlePhase::ForcedSwitch
        | BattlePhase::Revive
        | BattlePhase::TurnResolution
        | BattlePhase::Finished => PhaseInvariants {
            faints_resolved: true,
        },
        // Never observable (`phase_admits`): nothing is asserted of it.
        BattlePhase::EndTurn => PhaseInvariants {
            faints_resolved: false,
        },
    }
}

/// Whether a battle hands control back in `phase` with `pending` execution — the pairs a
/// snapshot can hold (DESIGN.md §11.2).
pub(super) fn phase_admits(phase: BattlePhase, pending: &PendingExecution) -> bool {
    matches!(
        (phase, pending),
        // A turn's choices, and the battle over.
        (BattlePhase::TurnChoice | BattlePhase::Finished, PendingExecution::Idle)
            // A step between two actions of the turn.
            | (BattlePhase::TurnResolution, PendingExecution::Turn { .. })
            // A replacement: after a turn, mid-turn (U-turn, Gen 1-3's after each move) or
            // before the first turn (a lead's Eject Pack).
            | (
                BattlePhase::ForcedSwitch,
                PendingExecution::Idle | PendingExecution::Turn { .. } | PendingExecution::Start
            )
            // Revival Blessing's choice, mid-turn.
            | (BattlePhase::Revive, PendingExecution::Turn { .. })
    )
}

/// A snapshot's own coherence (`restore`): taken under these rules and this dex, at a moment
/// a battle hands control back (`phase_admits`).
pub(super) fn validate_snapshot_integrity(
    rules: &ResolvedRules,
    dex: &ResolvedDex,
    snapshot: &BattleSnapshot,
) -> Result<(), BattleInitError> {
    if snapshot.rules_fingerprint.as_str() != rules.fingerprint.0.as_str() {
        return Err(BattleInitError::SnapshotRulesMismatch);
    }
    if snapshot.dex_fingerprint != dex.fingerprint() {
        return Err(BattleInitError::SnapshotDexMismatch);
    }
    if !phase_admits(snapshot.state.phase, &snapshot.pending) {
        return Err(BattleInitError::SnapshotPhaseMismatch {
            phase: snapshot.state.phase,
        });
    }
    Ok(())
}
