//! The actions a side may take (`LegalActions`), listed for a caller that picks among them.

use crate::dex::ResolvedDex;
use crate::ids::{MoveSlot, PokemonId, PositionId, SideId};
use crate::rules::{DeclaredTarget, ResolvedRules};
use crate::state::BattleState;

use super::options::{SlotCheck, Trapped};
use super::side_choice::ActionChoice;
use super::{mechanic, options, validate};

/// What a side can choose at a turn's request, compact (DESIGN.md §48.5): what
/// [`BattleEngine::choice_options`](crate::BattleEngine::choice_options) lists — each move's
/// declared targets, the switches, the gimmicks, the action
/// a Pokémon is held to — as bit masks, without the reasons a move is refused and without
/// allocating, for rollouts, search and training, which ask at every request. The same checks
/// decide both.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegalActions {
    pub side: SideId,
    actors: [Option<ActorActions>; MAX_ACTORS],
}

/// The most Pokémon a side has on the field (a triple battle's three).
const MAX_ACTORS: usize = crate::rules::MAX_POSITIONS / 2;

impl LegalActions {
    /// The side's Pokémon on the field, in position order.
    pub fn actors(&self) -> impl Iterator<Item = &ActorActions> {
        self.actors.iter().flatten()
    }
}

/// What one Pokémon on the field can choose ([`ActorOptions`](super::ActorOptions), compact).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActorActions {
    pub actor: PokemonId,
    pub position: PositionId,
    /// Per move slot, the declared targets a move action without a mechanic accepts: bit 0 for
    /// no target named, bit `1 + i` for the position whose `PositionId::index` is `i`; 0 for a
    /// move it cannot choose, or a slot it does not have.
    pub move_targets: [u8; 4],
    /// The team members it can switch to: bit `n` for `PokemonId(n)`.
    pub switches: u64,
    pub trapped: Trapped,
    /// The gimmicks it may ask for (`MechanicOptions`): Terastallization, Mega Evolution, Ultra
    /// Burst, Dynamax, and the slots whose move has a Z-Move (bit per slot).
    pub tera: bool,
    pub mega: bool,
    pub ultra_burst: bool,
    pub dynamax: bool,
    pub z_moves: u8,
    /// The one action its request holds, when it is held to one ([`ActorOptions::locked`](super::ActorOptions::locked)).
    pub locked: Option<ActionChoice>,
}

impl ActorActions {
    /// The declared targets a move action of `slot` accepts, in position order (none named
    /// first).
    pub fn targets(&self, slot: MoveSlot) -> impl Iterator<Item = Option<DeclaredTarget>> {
        let bits = self.move_targets[slot.index()];
        (0..8u8)
            .filter(move |bit| bits & (1 << bit) != 0)
            .map(|bit| {
                bit.checked_sub(1)
                    .map(|index| DeclaredTarget(PositionId::new_unchecked(index)))
            })
    }

    /// The team members it can switch to.
    pub fn switch_targets(&self) -> impl Iterator<Item = PokemonId> {
        let bits = self.switches;
        (0..64u8)
            .filter(move |n| bits & (1 << n) != 0)
            .map(PokemonId)
    }
}

/// [`choice_options`], compact ([`LegalActions`]).
pub fn legal_actions(
    state: &BattleState,
    rules: &ResolvedRules,
    dex: &ResolvedDex,
    side: SideId,
) -> LegalActions {
    legal_actions_struggling(state, rules, dex, side).0
}

/// The actors a request found must Struggle (`must_struggle`).
pub(crate) type Struggling =
    crate::inline_vec::InlineVec<PokemonId, { crate::rules::MAX_POSITIONS }>;

/// `legal_actions`, with the actors it found must Struggle: the engine keeps them with the
/// request, for the turn the choices start (`BattleEngine::known_struggling`, DESIGN.md §48.5
/// item 18).
pub(crate) fn legal_actions_struggling(
    state: &BattleState,
    rules: &ResolvedRules,
    dex: &ResolvedDex,
    side: SideId,
) -> (LegalActions, Struggling) {
    let mut found = Struggling::new();
    let positions = rules.topology.positions();
    let target_bit = |target: Option<DeclaredTarget>| match target {
        None => 1u8,
        Some(DeclaredTarget(position)) => 1 << (1 + position.index()),
    };
    let mut legal = LegalActions {
        side,
        actors: Default::default(),
    };
    let actors = positions
        .iter()
        .filter(|position| position.side == side)
        .filter_map(|position| {
            let actor = state.pokemon_at_position(position.id, &rules.topology)?;
            let pokemon = state.pokemon(actor)?;
            let struggling = validate::must_struggle(state, rules, dex, actor);
            if struggling {
                found.push(actor);
            }
            let free = validate::chooses_its_move_with(state, rules, actor, struggling);
            let mut move_targets = [0u8; 4];
            // The targets a pattern accepts, worked out once for the actor's slots that share it.
            let mut by_pattern: [Option<(crate::rules::TargetPattern, u8)>; 4] = [None; 4];
            for (index, _) in pokemon.move_slots().iter().enumerate().take(4) {
                let Some(slot) = u8::try_from(index).ok().and_then(MoveSlot::new) else {
                    continue;
                };
                let check = SlotCheck::of(state, rules, dex, actor, free, slot);
                let accepted = |check: &SlotCheck| {
                    std::iter::once(None)
                        .chain(positions.iter().map(|p| Some(DeclaredTarget(p.id))))
                        .filter(|target| check.outcome(state, rules, actor, *target).is_ok())
                        .fold(0, |bits, target| bits | target_bit(target))
                };
                move_targets[index] = match check {
                    // A refusal refuses every target, and no pattern refuses one.
                    SlotCheck::Refused(_) => 0,
                    SlotCheck::AnyTarget => std::iter::once(None)
                        .chain(positions.iter().map(|p| Some(DeclaredTarget(p.id))))
                        .fold(0, |bits, target| bits | target_bit(target)),
                    SlotCheck::Pattern(pattern) => {
                        match by_pattern
                            .iter()
                            .flatten()
                            .find(|(seen, _)| *seen == pattern)
                        {
                            Some((_, bits)) => *bits,
                            None => {
                                let bits = accepted(&check);
                                by_pattern[index] = Some((pattern, bits));
                                bits
                            }
                        }
                    }
                };
                debug_assert_eq!(
                    move_targets[index],
                    accepted(&check),
                    "a slot's targets, worked out once a pattern"
                );
            }
            let trapped = options::actor_trapped(state, rules, dex, actor);
            let switches = state
                .side(side)
                .team
                .iter()
                .filter(|member| options::may_switch_to(state, side, trapped, **member))
                .fold(0u64, |bits, member| bits | (1 << member.0));
            let first_target = |bits: u8| {
                (bits != 0).then(|| {
                    let bit = bits.trailing_zeros() as u8;
                    bit.checked_sub(1)
                        .map(|index| DeclaredTarget(PositionId::new_unchecked(index)))
                })
            };
            let locked = options::held_action(
                pokemon,
                free,
                pokemon
                    .move_slots()
                    .iter()
                    .enumerate()
                    .filter_map(|(index, slot_state)| {
                        let slot = MoveSlot::new(u8::try_from(index).ok()?)?;
                        Some((
                            slot,
                            slot_state.move_id,
                            first_target(*move_targets.get(index)?),
                        ))
                    }),
            );
            let mechanics = mechanic::mechanic_options_with(state, rules, dex, actor, struggling);
            Some(ActorActions {
                actor,
                position: position.id,
                move_targets,
                switches,
                trapped,
                tera: mechanics.tera.is_some(),
                mega: mechanics.mega.is_some(),
                ultra_burst: mechanics.ultra_burst.is_some(),
                dynamax: mechanics.dynamax,
                z_moves: mechanics
                    .z_moves
                    .iter()
                    .enumerate()
                    .filter(|(_, z)| z.is_some())
                    .fold(0, |bits, (index, _)| bits | (1 << index)),
                locked,
            })
        });
    for (place, actor) in legal.actors.iter_mut().zip(actors) {
        *place = Some(actor);
    }
    (legal, found)
}
