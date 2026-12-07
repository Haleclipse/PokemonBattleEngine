//! `ChoiceError`: why a choice is refused.

use crate::ids::{ItemId, MoveId, MoveSlot, PokemonId, PositionId, SideId};
use crate::rules::TargetError;
use crate::state::{FieldConditionKind, VolatileConditionKind};

use super::side_choice::MechanicChoice;

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(not(feature = "internals"), non_exhaustive)]
pub enum ChoiceError {
    WrongSide {
        expected: SideId,
        actual: SideId,
    },
    WrongActionCount {
        expected: usize,
        actual: usize,
    },
    ActorIsNotActive(PokemonId),
    DuplicateActor(PokemonId),
    InvalidMoveSlot {
        actor: PokemonId,
        slot: MoveSlot,
    },
    NoPp {
        actor: PokemonId,
        move_id: MoveId,
    },
    UnknownMove(MoveId),
    /// The move is disabled for this Pokémon right now (Showdown's request-side lock):
    /// Taunt (status moves), Encore (anything but the encored move), Disable (the sealed
    /// move), Heal Block (moves that heal), Throat Chop (sound moves), a Choice item or Gorilla
    /// Tactics (anything but the locked move: `ChoiceLock`), Torment (the last move), a foe's
    /// Imprison (the moves it knows).
    MoveDisabled {
        actor: PokemonId,
        move_id: MoveId,
        by: VolatileConditionKind,
    },
    /// Showdown `cantusetwice` (Gigaton Hammer, Blood Moon): the move its user used last is off
    /// the request.
    MoveUsedTwice {
        actor: PokemonId,
        move_id: MoveId,
    },
    /// The move's own `onDisableMove` keeps it off the request: Belch before its user has eaten
    /// a berry, Stuff Cheeks while it holds none.
    MoveDisabledByItself {
        actor: PokemonId,
        move_id: MoveId,
    },
    /// Showdown `maxMoveDisabled`: a Max Move whose base move is out of PP, or a status move
    /// under an Assault Vest or Taunt (R-M10-5).
    MaxMoveDisabled {
        actor: PokemonId,
        move_id: MoveId,
    },
    /// The move is off the request because of the Pokémon's item (Assault Vest: status moves).
    /// Showdown: the item's `onDisableMove`.
    MoveDisabledByItem {
        actor: PokemonId,
        move_id: MoveId,
        item: ItemId,
    },
    /// The move is off the request because of the field (Gravity: the airborne moves).
    /// Showdown: the pseudo-weather's `onDisableMove`.
    MoveDisabledByField {
        actor: PokemonId,
        move_id: MoveId,
        by: FieldConditionKind,
    },
    /// The dex resolved the move as `PrimaryEffect::Unsupported`.
    UnsupportedMove(MoveId),
    /// A multi-turn move in progress (Fly, Dig, Solar Beam) removes the option to switch
    /// (Showdown `trapped` on a `lockedMove` request).
    Trapped {
        actor: PokemonId,
        by: VolatileConditionKind,
    },
    /// The Revive answer names a Pokémon that is not one of the request's fainted candidates.
    NotRevivable(PokemonId),
    /// A Pokémon's ability keeps the Pokémon from switching (Shadow Tag, Arena Trap, Magnet
    /// Pull). Showdown: the ability's `onFoeTrapPokemon` / `onAnyTrapPokemon`, a hidden trap
    /// (`tryTrap(true)`) its request shows as maybe (`Trapped::Maybe`): the error names neither
    /// the Pokémon nor its ability (`Can't switch: The active Pokémon is trapped`, DESIGN.md §47.0
    /// item 14).
    TrappedByAbility {
        actor: PokemonId,
    },
    /// The field keeps the Pokémon from switching (Fairy Lock). Showdown: the
    /// pseudo-weather's `onTrapPokemon`.
    TrappedByField {
        actor: PokemonId,
        by: FieldConditionKind,
    },
    InvalidTarget(TargetError),
    SwitchTargetNotOnTeam(PokemonId),
    SwitchTargetAlreadyActive(PokemonId),
    SwitchTargetFainted(PokemonId),
    DuplicateSwitchTarget(PokemonId),
    MechanicUnavailable(MechanicChoice),
    DuplicateMechanic(MechanicChoice),
    /// This Pokémon or this move cannot use the mechanic (Showdown `canTerastallize`
    /// returning null for a Pokémon that already Terastallized).
    MechanicNotApplicable {
        actor: PokemonId,
        mechanic: MechanicChoice,
    },
    WrongReplacementCount {
        expected: usize,
        actual: usize,
    },
    InvalidReplacementPosition(PositionId),
    DuplicateReplacementPosition(PositionId),
}
