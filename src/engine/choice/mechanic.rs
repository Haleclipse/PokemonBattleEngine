//! What a Pokémon may do beside its move this turn (`MechanicOptions`): Mega Evolution, a
//! Z-Move, Dynamax, Terastallization.

use crate::dex::ResolvedDex;
use crate::ids::PokemonId;
use crate::rules::ResolvedRules;
use crate::state::{BattleState, MechanicUsage};

use super::validate;

/// What the choice layer offers one Pokémon this turn (DESIGN.md §44.9, the user's Q3 answer):
/// a read-only view of the gimmicks available to it, mirroring what `validate_side_choice`
/// accepts. The fields are gated on the rules' `SpecialMechanics`, so a mechanic the rules or
/// the format do not allow is never offered — and neither is one the engine has no semantic
/// implementation for yet (the batch that implements it fills its field in).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MechanicOptions {
    /// Mega Evolution (O.3): the forme it would become.
    pub mega: Option<crate::ids::SpeciesId>,
    /// Ultra Burst (O.3, Q1: a mechanic of its own).
    pub ultra_burst: Option<crate::ids::SpeciesId>,
    /// Z-Moves (O.4): one entry per move slot, `None` where the slot has no Z-Move.
    pub z_moves: Vec<Option<ZMoveOption>>,
    /// Dynamax (O.5a).
    pub dynamax: bool,
    /// The Max Moves its slots would become (O.5a), once Dynamax is implemented.
    pub max_moves: Option<Vec<MaxMoveOption>>,
    /// Terastallization (Design §44.6): the Tera type it would take.
    pub tera: Option<crate::dex::PokemonType>,
}

/// One move slot's Z-Move (DESIGN.md §44.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ZMoveOption {
    pub move_id: crate::ids::MoveId,
    pub target: crate::rules::TargetPattern,
}

/// One move slot's Max Move (DESIGN.md §44.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MaxMoveOption {
    pub move_id: crate::ids::MoveId,
    pub target: crate::rules::TargetPattern,
    pub disabled: bool,
}

impl MechanicOptions {
    /// Whether the Pokémon has no gimmick at all.
    pub fn is_empty(&self) -> bool {
        self.mega.is_none()
            && self.ultra_burst.is_none()
            && self.z_moves.iter().all(Option::is_none)
            && !self.dynamax
            && self.tera.is_none()
    }
}

/// The gimmicks `state` offers `pokemon` right now (Showdown `getMoveRequestData`'s
/// `canMegaEvo` / `canZMove` / `canDynamax` / `canTerastallize`, and the conditions its
/// `chooseMove` refuses them under): a Pokémon that is locked, recharging or struggling is
/// offered none, and a mechanic its side has spent is gone.
pub fn mechanic_options(
    state: &BattleState,
    rules: &ResolvedRules,
    dex: &ResolvedDex,
    pokemon: PokemonId,
) -> MechanicOptions {
    mechanic_options_with(
        state,
        rules,
        dex,
        pokemon,
        validate::must_struggle(state, rules, dex, pokemon),
    )
}

/// `mechanic_options`, whether the Pokémon must Struggle known (`must_struggle`, asked once for
/// all of a request's checks, DESIGN.md §48.5).
pub(super) fn mechanic_options_with(
    state: &BattleState,
    rules: &ResolvedRules,
    dex: &ResolvedDex,
    pokemon: PokemonId,
    struggling: bool,
) -> MechanicOptions {
    let mut options = MechanicOptions::default();
    let Some(poke) = state.pokemon(pokemon) else {
        return options;
    };
    let side = state.side(poke.side);
    let locked = poke.hard_lock().is_some()
        || poke.semi_locked_move().is_some()
        || validate::recharging(state, pokemon)
        || struggling;
    if locked {
        return options;
    }
    // Terastallization: the side has not spent it and the Pokémon has not taken a Tera type.
    if rules.special.tera
        && side.mechanics.tera == MechanicUsage::Available
        && poke.terastallized.is_none()
    {
        options.tera = Some(poke.tera_type);
    }
    // Z-Moves: one entry per move slot, `None` where the slot has no Z-Move (Showdown
    // `canZMove`'s `zMoves` array).
    if rules.special.z_move && side.mechanics.z_move == MechanicUsage::Available {
        options.z_moves = poke
            .move_slots()
            .iter()
            .map(|slot| {
                if slot.pp == 0 {
                    return None;
                }
                let base = dex.move_by_id(slot.move_id)?;
                let z = crate::engine::z_move_execution(state, rules, dex, pokemon, base)?;
                Some(ZMoveOption {
                    move_id: z.move_def.id,
                    target: z.move_def.target,
                })
            })
            .collect();
    }
    // Dynamax (DESIGN.md §44.5): its conditions, and the Max Moves the slots would become.
    if rules.special.dynamax
        && side.mechanics.dynamax == MechanicUsage::Available
        && crate::engine::can_dynamax(state, dex, pokemon)
    {
        // Showdown's `maxMoves` has one entry per move slot, in order; one the engine cannot
        // name (no Max Move) is left out, and Dynamax is offered only when at least one
        // remains.
        let max_moves = poke
            .move_slots()
            .iter()
            .filter_map(|slot| {
                let base = dex.move_by_id(slot.move_id)?;
                let modified =
                    crate::engine::modified_move_cow(state, rules, pokemon, base, false).0;
                let max = crate::engine::max_move_for(dex, &modified)?;
                Some(MaxMoveOption {
                    move_id: max,
                    target: dex
                        .move_by_id(max)
                        .map_or(crate::rules::TargetPattern::SelectedAdjacent, |def| {
                            def.target
                        }),
                    disabled: slot.pp == 0,
                })
            })
            .collect::<Vec<_>>();
        if !max_moves.is_empty() {
            options.dynamax = true;
            options.max_moves = Some(max_moves);
        }
    }
    // Mega Evolution (DESIGN.md §44.3): what the Pokémon may become, fixed as the battle was
    // built (`canMegaEvo` / `canUltraBurst`), and the side has not spent the mechanic.
    if rules.special.mega {
        if side.mechanics.mega == MechanicUsage::Available {
            options.mega = poke.mega_evolves_into;
        }
        if side.mechanics.ultra_burst == MechanicUsage::Available {
            options.ultra_burst = poke.ultra_bursts_into;
        }
    }
    options
}
