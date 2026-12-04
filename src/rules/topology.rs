use crate::ids::{PokemonId, PositionId, SideId};
use crate::inline_vec::InlineVec;
use crate::spec::BattleMode;

/// The most positions a battle has (doubles: four; six leaves room for triples): what a list of
/// positions, or of the Pokémon on them, holds inline (DESIGN.md §48.5).
pub const MAX_POSITIONS: usize = 6;

/// Positions, as the topology lists them.
pub type Positions = InlineVec<PositionId, MAX_POSITIONS>;

/// Pokémon on the field, at most one per position.
pub type OnField = InlineVec<PokemonId, MAX_POSITIONS>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PositionSpec {
    pub id: PositionId,
    pub side: SideId,
    pub slot: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BattleTopology {
    mode: BattleMode,
    active_slots_per_side: u8,
    positions: Vec<PositionSpec>,
}

impl BattleTopology {
    pub fn singles() -> Self {
        Self::build(BattleMode::Singles, 1)
    }

    pub fn doubles() -> Self {
        Self::build(BattleMode::Doubles, 2)
    }

    fn build(mode: BattleMode, active_slots_per_side: u8) -> Self {
        let mut positions = Vec::new();
        for side in [SideId::P1, SideId::P2] {
            for slot in 0..active_slots_per_side {
                let id = PositionId::new_unchecked(side.ordinal() * active_slots_per_side + slot);
                positions.push(PositionSpec { id, side, slot });
            }
        }

        debug_assert!(
            positions
                .iter()
                .enumerate()
                .all(|(index, position)| position.id.index() == index),
            "positions in id order"
        );
        Self {
            mode,
            active_slots_per_side,
            positions,
        }
    }

    pub fn mode(&self) -> BattleMode {
        self.mode
    }

    pub fn active_slots_per_side(&self) -> u8 {
        self.active_slots_per_side
    }

    pub fn positions(&self) -> &[PositionSpec] {
        &self.positions
    }

    /// The position of a side's slot. `positions` is in id order, a side's slots together
    /// (`build`), so it is the one at `side × slots + slot` (DESIGN.md §48.5).
    pub fn position(&self, side: SideId, slot: u8) -> Option<PositionId> {
        if slot >= self.active_slots_per_side {
            return None;
        }
        let index = usize::from(side.ordinal() * self.active_slots_per_side + slot);
        self.positions.get(index).map(|position| position.id)
    }

    /// A position's place on the field: the spec at its id's index.
    pub fn spec(&self, position: PositionId) -> Option<PositionSpec> {
        self.positions.get(position.index()).copied()
    }

    pub fn all_foes(&self, source: PositionId) -> Positions {
        let Some(source) = self.spec(source) else {
            return Positions::new();
        };

        self.positions
            .iter()
            .filter(|candidate| candidate.side != source.side)
            .map(|candidate| candidate.id)
            .collect()
    }

    pub fn adjacent_foes(&self, source: PositionId) -> Positions {
        // Singles and Doubles both treat all opposing active slots as adjacent.
        // Triples can later replace this with a real adjacency graph without changing effects.
        self.all_foes(source)
    }

    /// Allies first, then foes: the order Showdown resolves `allAdjacent` targets in (and
    /// reports a spread move's hits).
    pub fn all_adjacent(&self, source: PositionId) -> Positions {
        let mut positions = self.adjacent_allies(source);
        positions.extend(self.adjacent_foes(source));
        positions
    }

    pub fn adjacent_allies(&self, source: PositionId) -> Positions {
        let Some(source) = self.spec(source) else {
            return Positions::new();
        };

        self.positions
            .iter()
            .filter(|candidate| candidate.side == source.side && candidate.id != source.id)
            .map(|candidate| candidate.id)
            .collect()
    }
}
