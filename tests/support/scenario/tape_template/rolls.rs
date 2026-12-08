//! The search's results (`RollSearch`), the holds on 1 HP the log shows (`ShownHolds`), and the
//! open rolls a plan leaves.

use pokemon_battle_engine::BattleEngine;
use pokemon_battle_engine::engine::{BattleSnapshot, EngineStep, SideChoice, TraceEvent};
use pokemon_battle_engine::ids::PokemonId;
use pokemon_battle_engine::state::{RandomOverride, RandomRequestKind};

/// What `search_rolls` found for one action.
pub(in crate::support::scenario) struct RollSearch {
    /// The engine after the action, its step, and the complete tape that produced it.
    pub(in crate::support::scenario) chosen:
        Option<(BattleEngine, EngineStep, Vec<RandomOverride>)>,
    /// The attempts of the slot that could not be matched (for the report).
    pub(in crate::support::scenario) seen: Vec<(u16, Vec<(PokemonId, u16)>)>,
    /// Other complete tapes that reproduce the action just as well but leave a deferred
    /// Substitute (struck again later in the boundary, so the frame says nothing about it
    /// yet) with other HP: one per HP value, for the backtracking in `drive_to_boundary`.
    pub(in crate::support::scenario) alternatives: Vec<Vec<RandomOverride>>,
}

/// How well a roll set reproduces an action: the hits whose landing on a Substitute or a body
/// matches the log, in order; the HP commits matched in order; whether the count matches; the
/// Substitutes matched; and how close the rest are.
pub(in crate::support::scenario) type RollScore =
    (usize, usize, bool, usize, std::cmp::Reverse<u32>);

/// A turn submitted with an undecided Gen 2-3 Quick Claw roll: the snapshot before it, the
/// choices, the tape used and the other outcome's.
pub(in crate::support::scenario) type TurnRetry = (
    BattleSnapshot,
    [SideChoice; 2],
    Vec<RandomOverride>,
    Vec<RandomOverride>,
);

/// A damage roll left open for the search, but optional: the hit may not draw it (DESIGN.md
/// R-M8-84). Marked by a value no roll takes; `search_rolls` fills it like an open slot.
pub(in crate::support::scenario) fn open_optional_roll() -> RandomOverride {
    RandomOverride::range(RandomRequestKind::DamageRoll, u16::MAX).optional()
}

pub(in crate::support::scenario) fn is_open_optional_roll(entry: &Option<RandomOverride>) -> bool {
    entry.is_some_and(|entry| entry == open_optional_roll())
}

/// The value past which a damage roll marks an open Psywave roll (`open_psywave_roll`).
const OPEN_PSYWAVE: u16 = 0xff00;

/// Psywave's damage roll left open for the search: its damage hides behind a Substitute that is
/// struck again later in the boundary, so only the rolls together settle it (R-M11-151). Marked
/// by a value no roll takes, carrying its user's level; `search_rolls` fills it from Psywave's
/// own range (`engine::psywave_range`).
pub(in crate::support::scenario) fn open_psywave_roll(level: u8) -> RandomOverride {
    RandomOverride::range(
        RandomRequestKind::DamageRoll,
        OPEN_PSYWAVE + u16::from(level),
    )
}

/// The user's level an open Psywave roll carries.
pub(in crate::support::scenario) fn open_psywave_level(
    entry: &Option<RandomOverride>,
) -> Option<u8> {
    match entry {
        Some(RandomOverride {
            kind: RandomRequestKind::DamageRoll,
            value: pokemon_battle_engine::state::RandomOverrideValue::Range(value),
            optional: false,
        }) if *value > OPEN_PSYWAVE => u8::try_from(value - OPEN_PSYWAVE).ok(),
        _ => None,
    }
}

/// The holds on 1 HP an action's log names: whose Focus Sash held (`-enditem|p|Focus Sash`), whose
/// Focus Band (`-activate|p|item: Focus Band`), whose Sturdy (`-ability|p|Sturdy`) and whose
/// Endure (`-activate|p|move: Endure`, E5c). A roll that
/// leaves a Pokémon on 1 by itself shows the same HP; the search keeps the rolls under which each
/// held where the log says, nowhere else (R-M10-41: a hold names its item or ability).
#[derive(Debug, Default, PartialEq, Eq)]
pub(in crate::support::scenario) struct ShownHolds {
    pub(in crate::support::scenario) sashes: Vec<PokemonId>,
    pub(in crate::support::scenario) bands: Vec<PokemonId>,
    pub(in crate::support::scenario) sturdy: Vec<PokemonId>,
    pub(in crate::support::scenario) endures: Vec<PokemonId>,
    /// The Gen 4 sashes the action's Knock Off, Thief or Covet took (`ActionOracle::focus_sash_knocked_off`):
    /// held or not, the log is the same (R-M11-129).
    pub(in crate::support::scenario) unseen_sashes: Vec<PokemonId>,
}

impl ShownHolds {
    /// Whether a candidate's holds (`of`) are the ones the log names, a sash whose hold cannot be
    /// seen either way.
    pub(in crate::support::scenario) fn admits(&self, shown: &ShownHolds) -> bool {
        let seen = |sashes: &[PokemonId]| -> Vec<PokemonId> {
            sashes
                .iter()
                .copied()
                .filter(|id| !self.unseen_sashes.contains(id))
                .collect()
        };
        seen(&shown.sashes) == seen(&self.sashes)
            && shown.bands == self.bands
            && shown.sturdy == self.sturdy
            && shown.endures == self.endures
    }

    /// The holds a candidate's trace shows (its `DamageReduced` by each; Gen 4's sash holds
    /// every hit of the move, its line written once).
    pub(in crate::support::scenario) fn of(events: &[TraceEvent]) -> Self {
        use pokemon_battle_engine::engine::EffectSource;
        use pokemon_battle_engine::ids::{AbilityId, ItemId, MoveId};
        let mut holds = Self::default();
        for event in events {
            let TraceEvent::DamageReduced { target, by, .. } = event else {
                continue;
            };
            let list = match by {
                EffectSource::Item {
                    item: ItemId::FOCUS_SASH,
                    ..
                } => &mut holds.sashes,
                EffectSource::Item {
                    item: ItemId::FOCUS_BAND,
                    ..
                } => &mut holds.bands,
                EffectSource::Ability {
                    ability: AbilityId::STURDY,
                    ..
                } => &mut holds.sturdy,
                EffectSource::Move {
                    move_id: MoveId::ENDURE,
                    ..
                } => &mut holds.endures,
                _ => continue,
            };
            list.push(*target);
        }
        holds.settled()
    }

    /// In order: a sash's holder once, a Focus Band's, Sturdy's and Endure's once for each hit
    /// it held (each writes its line: a Fury Swipes into Endure from more than the target's HP
    /// holds every hit, R-M11-283).
    pub(in crate::support::scenario) fn settled(mut self) -> Self {
        self.sashes.sort();
        self.sashes.dedup();
        for list in [&mut self.bands, &mut self.sturdy, &mut self.endures] {
            list.sort();
        }
        self
    }
}
