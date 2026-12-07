//! What a side may choose, as its request shows it (`ChoiceOptions`): each actor's moves,
//! whether it is trapped, what it holds to.

use crate::dex::ResolvedDex;
use crate::ids::{MoveId, MoveSlot, PokemonId, PositionId, SideId};
use crate::rules::{DeclaredTarget, ResolvedRules};
use crate::state::BattleState;

use super::error::ChoiceError;
use super::mechanic::MechanicOptions;
use super::side_choice::ActionChoice;
use super::{mechanic, trapping, validate};

/// What a side can choose at its turn's request (DESIGN.md §47.0 items 10-11), one entry per
/// Pokémon on the field, in position order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChoiceOptions {
    pub side: SideId,
    pub actors: Vec<ActorOptions>,
}

/// What one Pokémon on the field can choose (Showdown's request, `active[i]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActorOptions {
    pub actor: PokemonId,
    pub position: PositionId,
    /// Every move slot, choosable or not.
    pub moves: Vec<MoveOption>,
    /// The team members it can switch to: none while it is trapped for all to see
    /// (`Trapped::Yes`); while it may be (`Trapped::Maybe`), the switch is tried as it is chosen.
    pub switches: Vec<PokemonId>,
    pub trapped: Trapped,
    pub mechanics: MechanicOptions,
    /// The one action its request holds, when it is held to one (recharging, struggling, a
    /// move it is locked into, Gen 1's "Fight" alone): choose it, whatever `moves` says.
    pub locked: Option<ActionChoice>,
}

/// Whether a Pokémon is trapped, as its player knows (Showdown's request `trapped` /
/// `maybeTrapped`, DESIGN.md §47.0 item 14): a trap for all to see (Mean Look, a partial trap,
/// a lock, Fairy Lock …); one a foe's ability may set — its own, or one its species may have
/// (`MaybeTrappedBy`), whether or not it does; or none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(feature = "internals"), non_exhaustive)]
pub enum Trapped {
    No,
    Maybe,
    Yes,
}

/// One move slot (Showdown's request, `moves[i]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveOption {
    pub slot: MoveSlot,
    pub move_id: MoveId,
    pub pp: u8,
    pub max_pp: u8,
    pub target: crate::rules::TargetPattern,
    /// The declared targets `validate_choice` accepts for it (`None`: no target named), in
    /// position order; none when the move cannot be chosen.
    pub targets: Vec<Option<DeclaredTarget>>,
    /// Why it cannot be chosen, when it cannot.
    pub refused: Option<ChoiceError>,
}

/// What `side` can choose at a turn's request: built from `validate_side_choice`'s own checks
/// of one action (`validate_move_action` — a slot's move once, `usable_move`, then each target,
/// `target_valid` — and `validate_switch_action`), so every move, target and switch it lists is
/// one `validate_choice` accepts, and none it leaves out is. What it does not
/// show are the side's own limits on its actions together: a mechanic of a kind once, a team
/// member switched in once. A `Pass` is accepted for any Pokémon.
pub fn choice_options(
    state: &BattleState,
    rules: &ResolvedRules,
    dex: &ResolvedDex,
    side: SideId,
) -> ChoiceOptions {
    // The targets a move may name: none, or any position on the field.
    let targets: Vec<Option<DeclaredTarget>> = std::iter::once(None)
        .chain(
            rules
                .topology
                .positions()
                .iter()
                .map(|position| Some(DeclaredTarget(position.id))),
        )
        .collect();
    let actors = rules
        .topology
        .positions()
        .iter()
        .filter(|position| position.side == side)
        .filter_map(|position| {
            let actor = state.pokemon_at_position(position.id, &rules.topology)?;
            let pokemon = state.pokemon(actor)?;
            // `validate_move_action` without a mechanic, for every slot and target: whether the
            // Pokémon chooses its move at all, asked once; each slot's move once; each target.
            let struggling = validate::must_struggle(state, rules, dex, actor);
            let free = validate::chooses_its_move_with(state, rules, actor, struggling);
            let moves: Vec<MoveOption> = pokemon
                .move_slots()
                .iter()
                .enumerate()
                .filter_map(|(index, slot_state)| {
                    let slot = MoveSlot::new(u8::try_from(index).ok()?)?;
                    let check = SlotCheck::of(state, rules, dex, actor, free, slot);
                    let outcomes: Vec<(Option<DeclaredTarget>, Result<(), ChoiceError>)> = targets
                        .iter()
                        .map(|target| (*target, check.outcome(state, rules, actor, *target)))
                        .collect();
                    let accepted: Vec<Option<DeclaredTarget>> = outcomes
                        .iter()
                        .filter(|(_, outcome)| outcome.is_ok())
                        .map(|(target, _)| *target)
                        .collect();
                    // Why none is: the move's own refusal over a target's, when there is one.
                    let refused = accepted
                        .is_empty()
                        .then(|| {
                            let errors = || outcomes.iter().filter_map(|(_, o)| o.clone().err());
                            errors()
                                .find(|error| !matches!(error, ChoiceError::InvalidTarget(_)))
                                .or_else(|| errors().next())
                        })
                        .flatten();
                    let pattern = dex.move_by_id(slot_state.move_id).map_or(
                        slot_state
                            .target
                            .unwrap_or(crate::rules::TargetPattern::SelectedAdjacent),
                        |move_def| {
                            validate::request_target(
                                state,
                                rules,
                                pokemon,
                                move_def,
                                slot_state.target,
                            )
                        },
                    );
                    Some(MoveOption {
                        slot,
                        move_id: slot_state.move_id,
                        pp: slot_state.pp,
                        max_pp: slot_state.max_pp,
                        target: pattern,
                        targets: accepted,
                        refused,
                    })
                })
                .collect();
            let trapped = actor_trapped(state, rules, dex, actor);
            let switches: Vec<PokemonId> = state
                .side(side)
                .team
                .iter()
                .copied()
                .filter(|member| may_switch_to(state, side, trapped, *member))
                .collect();
            let locked = held_action(
                pokemon,
                free,
                moves
                    .iter()
                    .map(|option| (option.slot, option.move_id, option.targets.first().copied())),
            );
            Some(ActorOptions {
                actor,
                position: position.id,
                moves,
                switches,
                trapped,
                mechanics: mechanic::mechanic_options_with(state, rules, dex, actor, struggling),
                locked,
            })
        })
        .collect();
    ChoiceOptions { side, actors }
}

/// One move slot's check for a move action without a mechanic (`validate_move_action`), whatever
/// the target: refused, any target, or the targets its pattern accepts (`target_valid`) — what
/// `choice_options` and `legal_actions` both read (DESIGN.md §48.5).
pub(super) enum SlotCheck {
    Refused(ChoiceError),
    AnyTarget,
    Pattern(crate::rules::TargetPattern),
}

impl SlotCheck {
    /// `free`: whether the Pokémon chooses its move at all (`chooses_its_move`).
    pub(super) fn of(
        state: &BattleState,
        rules: &ResolvedRules,
        dex: &ResolvedDex,
        actor: PokemonId,
        free: bool,
        slot: MoveSlot,
    ) -> Self {
        if !free {
            return Self::AnyTarget;
        }
        match validate::usable_move(state, rules, dex, actor, slot, None) {
            Err(error) => Self::Refused(error),
            Ok(None) => Self::AnyTarget,
            Ok(Some(pattern)) => Self::Pattern(pattern),
        }
    }

    pub(super) fn outcome(
        &self,
        state: &BattleState,
        rules: &ResolvedRules,
        actor: PokemonId,
        target: Option<DeclaredTarget>,
    ) -> Result<(), ChoiceError> {
        match self {
            Self::Refused(error) => Err(error.clone()),
            Self::AnyTarget => Ok(()),
            Self::Pattern(pattern) => validate::target_valid(state, rules, actor, *pattern, target),
        }
    }
}

/// Whether a Pokémon is trapped as its player knows it (`ActorOptions::trapped`).
pub(super) fn actor_trapped(
    state: &BattleState,
    rules: &ResolvedRules,
    dex: &ResolvedDex,
    actor: PokemonId,
) -> Trapped {
    if trapping::trapped_by(state, rules, actor).is_some()
        || trapping::field_traps(state, rules, actor).is_some()
    {
        Trapped::Yes
    } else if trapping::maybe_trapped(state, rules, dex, actor) {
        Trapped::Maybe
    } else {
        Trapped::No
    }
}

/// A team member a Pokémon `trapped` so may switch to: a trap an ability may set is the
/// player's to find by switching.
pub(super) fn may_switch_to(
    state: &BattleState,
    side: SideId,
    trapped: Trapped,
    member: PokemonId,
) -> bool {
    trapped != Trapped::Yes && validate::switch_target_valid(state, side, member).is_ok()
}

/// The one action a Pokémon's request holds (`ActorOptions::locked`), when it is held to one —
/// not free to choose its move, or locked into one: the move it is locked into, else the first
/// slot with an accepted target, at its first. `slots`: each slot, its move, its first accepted
/// target.
pub(super) fn held_action(
    pokemon: &crate::state::PokemonState,
    free: bool,
    slots: impl Iterator<Item = (MoveSlot, MoveId, Option<Option<DeclaredTarget>>)>,
) -> Option<ActionChoice> {
    let lock = pokemon
        .hard_lock()
        .map(|lock| lock.move_id)
        .or_else(|| pokemon.semi_locked_move());
    if free && lock.is_none() {
        return None;
    }
    let mut first = None;
    for (slot, move_id, target) in slots {
        let Some(target) = target else {
            continue;
        };
        let action = ActionChoice::Move {
            slot,
            target,
            mechanic: None,
        };
        if Some(move_id) == lock {
            return Some(action);
        }
        first = first.or(Some(action));
    }
    first
}
