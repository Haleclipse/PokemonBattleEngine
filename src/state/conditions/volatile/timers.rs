//! `VolatileState`'s volatiles with a count or a duration: Dynamax, Gen 2 Toxic's counter, Yawn,
//! Magnet Rise, Telekinesis, Laser Focus, Micle Berry, Syrup Bomb, Perish Song, confusion,
//! Lock-On.

use crate::ids::PokemonId;

use super::kinds::{VolatileCondition, VolatileConditionKind};
use super::volatile_state::VolatileState;

impl VolatileState {
    /// Dynamax (DESIGN.md §44.5): the volatile with its counter and the max HP it doubled.
    pub fn set_dynamax(&mut self, base_max_hp: u16) {
        self.remove(VolatileConditionKind::Dynamax);
        self.entries.push(VolatileCondition::Dynamax {
            turns: 0,
            base_max_hp,
        });
    }

    /// The Dynamax volatile's `effectState.turns`, counted at the residual.
    pub fn dynamax_turns(&self) -> Option<u8> {
        self.entries.iter().find_map(|entry| match entry {
            VolatileCondition::Dynamax { turns, .. } => Some(*turns),
            _ => None,
        })
    }

    /// The max HP before the doubling (`baseMaxhp`).
    pub fn dynamax_base_max_hp(&self) -> Option<u16> {
        self.entries.iter().find_map(|entry| match entry {
            VolatileCondition::Dynamax { base_max_hp, .. } => Some(*base_max_hp),
            _ => None,
        })
    }

    /// A permanent forme change's new `baseMaxhp` under the Dynamax (`updateMaxHp`).
    pub fn set_dynamax_base_max_hp(&mut self, value: u16) {
        for entry in self.entries.iter_mut() {
            if let VolatileCondition::Dynamax { base_max_hp, .. } = entry {
                *base_max_hp = value;
            }
        }
    }

    /// The counter's next value; `None` when the volatile is gone.
    pub fn count_a_dynamax_turn(&mut self) -> Option<u8> {
        self.entries.iter_mut().find_map(|entry| match entry {
            VolatileCondition::Dynamax { turns, .. } => {
                *turns = turns.saturating_add(1);
                Some(*turns)
            }
            _ => None,
        })
    }

    /// Gen 2 Toxic (`residualdmg` `onStart`): the counter starts over at 0, the volatile is
    /// added if missing. Returns whether it was added.
    pub fn start_residual_damage(&mut self) -> bool {
        for entry in self.entries.iter_mut() {
            if let VolatileCondition::ResidualDamage { counter } = entry {
                *counter = 0;
                return false;
            }
        }
        self.entries
            .push(VolatileCondition::ResidualDamage { counter: 0 });
        true
    }

    pub fn residual_damage_counter(&self) -> Option<u8> {
        self.entries.iter().find_map(|entry| match entry {
            VolatileCondition::ResidualDamage { counter } => Some(*counter),
            _ => None,
        })
    }

    /// One after-action tick of a statused holder (`residualdmg` `onAfterMoveSelf`).
    pub fn advance_residual_damage(&mut self) {
        for entry in self.entries.iter_mut() {
            if let VolatileCondition::ResidualDamage { counter } = entry {
                *counter = counter.saturating_add(1);
            }
        }
    }

    /// Yawning for `turns`, at the doing of `source`'s side; false when already yawning.
    pub fn set_yawn(&mut self, turns: u8, source: Option<crate::ids::SideId>) -> bool {
        if self.contains(VolatileConditionKind::Yawn) {
            return false;
        }
        self.entries.push(VolatileCondition::Yawn { turns, source });
        true
    }

    /// The side whose Pokémon yawned at the holder.
    pub fn yawn_source(&self) -> Option<crate::ids::SideId> {
        self.entries.iter().find_map(|entry| match entry {
            VolatileCondition::Yawn { source, .. } => *source,
            _ => None,
        })
    }

    /// Magnet Rise for `turns`; false when already there.
    pub fn set_magnet_rise(&mut self, turns: u8) -> bool {
        if self.contains(VolatileConditionKind::MagnetRise) {
            return false;
        }
        self.entries.push(VolatileCondition::MagnetRise { turns });
        true
    }

    /// Telekinesis for `turns`; false when already there.
    pub fn set_telekinesis(&mut self, turns: u8) -> bool {
        if self.contains(VolatileConditionKind::Telekinesis) {
            return false;
        }
        self.entries.push(VolatileCondition::Telekinesis { turns });
        true
    }

    /// Lock-On on its user: the target and the turns left (Gen 3+).
    pub fn lock_on(&self) -> Option<(PokemonId, u8)> {
        self.entries.iter().find_map(|entry| match entry {
            VolatileCondition::LockOn { target, turns } => Some((*target, *turns)),
            _ => None,
        })
    }

    /// Sets Lock-On on its user anew, the one there replaced.
    pub fn set_lock_on(&mut self, target: PokemonId, turns: u8) {
        self.remove(VolatileConditionKind::LockOn);
        self.entries
            .push(VolatileCondition::LockOn { target, turns });
    }

    /// A Lock-On on `from` follows it to `to` (Gen 3-4 Baton Pass), its turns kept or set.
    pub fn retarget_lock_on(&mut self, from: PokemonId, to: PokemonId, turns: Option<u8>) {
        for entry in self.entries.iter_mut() {
            if let VolatileCondition::LockOn {
                target,
                turns: left,
            } = entry
                && *target == from
            {
                *target = to;
                if let Some(turns) = turns {
                    *left = turns;
                }
            }
        }
    }

    /// The Pokémon that threw the holder's Syrup Bomb.
    pub fn syrup_bomb_source(&self) -> Option<PokemonId> {
        self.entries.iter().find_map(|entry| match entry {
            VolatileCondition::SyrupBomb { source, .. } => Some(*source),
            _ => None,
        })
    }

    /// Micle Berry's boost, for `turns` (none: until used); false when it already has one
    /// (`addVolatile` fails, no `onRestart`).
    pub fn set_micle_berry(&mut self, turns: Option<u8>) -> bool {
        if self.contains(VolatileConditionKind::MicleBerry) {
            return false;
        }
        self.entries.push(VolatileCondition::MicleBerry { turns });
        true
    }

    /// Laser Focus for `turns`, started or restarted (Showdown `onRestart`: `duration = 2`).
    pub fn set_laser_focus(&mut self, turns: u8) {
        self.remove(VolatileConditionKind::LaserFocus);
        self.entries.push(VolatileCondition::LaserFocus { turns });
    }

    /// Syrup Bomb thrown by `source`, for `turns`; false when already there.
    pub fn set_syrup_bomb(&mut self, source: PokemonId, turns: u8) -> bool {
        if self.contains(VolatileConditionKind::SyrupBomb) {
            return false;
        }
        self.entries
            .push(VolatileCondition::SyrupBomb { source, turns });
        true
    }

    /// Perish Song's count (Showdown `duration: 4`); false when one is already running.
    pub fn set_perish_song(&mut self) -> bool {
        if self.contains(VolatileConditionKind::PerishSong) {
            return false;
        }
        self.entries
            .push(VolatileCondition::PerishSong { turns: 4 });
        true
    }

    /// One residual of Perish Song: the count left, `Some(0)` when it ran out (the volatile is
    /// then gone); `None` without the volatile.
    pub fn tick_perish_song(&mut self) -> Option<u8> {
        let left = self.entries.iter_mut().find_map(|entry| match entry {
            VolatileCondition::PerishSong { turns } => {
                *turns = turns.saturating_sub(1);
                Some(*turns)
            }
            _ => None,
        })?;
        if left == 0 {
            self.remove(VolatileConditionKind::PerishSong);
        }
        Some(left)
    }

    /// Returns false when already confused (Showdown: the effect fails to stack).
    pub fn set_confusion(&mut self, source: PokemonId, time: u16) -> bool {
        if self.contains(VolatileConditionKind::Confusion) {
            return false;
        }
        self.entries
            .push(VolatileCondition::Confusion { source, time });
        true
    }

    pub fn confusion_time(&self) -> Option<u16> {
        self.entries.iter().find_map(|entry| match entry {
            VolatileCondition::Confusion { time, .. } => Some(*time),
            _ => None,
        })
    }

    /// Decrements the confusion counter. Returns the new value; `Some(0)` means the confusion
    /// just ended and has been removed.
    pub fn tick_confusion(&mut self) -> Option<u16> {
        let index = self
            .entries
            .iter()
            .position(|entry| matches!(entry, VolatileCondition::Confusion { .. }))?;
        let remaining = match self.entries.entry_mut(index) {
            VolatileCondition::Confusion { time, .. } => {
                *time = time.saturating_sub(1);
                *time
            }
            _ => unreachable!(),
        };
        if remaining == 0 {
            self.entries.remove(index);
        }
        Some(remaining)
    }
}
