//! `VolatileState`'s protections and redirections: Protect and Endure with the stall counter,
//! Ally Switch's counter, Rage Powder and Follow Me, Gen 1-2's guards on the user, Substitute,
//! Magic Coat and Snatch.

use crate::ids::{MoveId, PokemonId};

use super::kinds::{ProtectKind, VolatileCondition, VolatileConditionKind};
use super::volatile_state::VolatileState;

impl VolatileState {
    pub fn set_protect(&mut self, source: PokemonId, turn: u32, kind: ProtectKind) {
        self.remove(VolatileConditionKind::Protect);
        self.entries.push(VolatileCondition::Protect {
            source,
            started_turn: turn,
            kind,
        });
    }

    /// The protecting move behind the `Protect` volatile, if any.
    pub fn protect_kind(&self) -> Option<ProtectKind> {
        self.entries.iter().find_map(|entry| match entry {
            VolatileCondition::Protect { kind, .. } => Some(*kind),
            _ => None,
        })
    }

    pub fn set_endure(&mut self, turn: u32) {
        self.remove(VolatileConditionKind::Endure);
        self.entries
            .push(VolatileCondition::Endure { started_turn: turn });
    }

    pub fn mark_substitute_broken(&mut self, by: MoveId) {
        self.remove(VolatileConditionKind::SubstituteBroken);
        self.entries
            .push(VolatileCondition::SubstituteBroken { by });
    }

    pub fn substitute_broken_by(&self) -> Option<MoveId> {
        self.entries.iter().find_map(|entry| match entry {
            VolatileCondition::SubstituteBroken { by } => Some(*by),
            _ => None,
        })
    }

    pub fn set_rage_powder(&mut self) -> bool {
        if self.contains(VolatileConditionKind::RagePowder) {
            return false;
        }
        self.entries.push(VolatileCondition::RagePowder);
        true
    }

    pub fn set_follow_me(&mut self) -> bool {
        if self.contains(VolatileConditionKind::FollowMe) {
            return false;
        }
        self.entries.push(VolatileCondition::FollowMe);
        true
    }

    /// Gen 1 Reflect / Light Screen, Gen 1-2 Mist on the user; false when it already has it
    /// (Gen 1's `onTryHit`, `addVolatile` failing) or `kind` is none of them.
    pub fn set_user_guard(&mut self, kind: VolatileConditionKind) -> bool {
        let entry = match kind {
            VolatileConditionKind::Reflect => VolatileCondition::Reflect,
            VolatileConditionKind::LightScreen => VolatileCondition::LightScreen,
            VolatileConditionKind::Mist => VolatileCondition::Mist,
            VolatileConditionKind::MudSport => VolatileCondition::MudSport,
            VolatileConditionKind::WaterSport => VolatileCondition::WaterSport,
            _ => return false,
        };
        if self.contains(kind) {
            return false;
        }
        self.entries.push(entry);
        true
    }

    pub fn stall_counter(&self) -> Option<u16> {
        self.entries.iter().find_map(|entry| match entry {
            VolatileCondition::Stall { counter, .. } => Some(*counter),
            _ => None,
        })
    }

    /// Ally Switch's own counter (Gen 9): `addVolatile('allyswitch')` starting at 3 and
    /// multiplying by 3 each consecutive use, capped at 729.
    pub fn ally_switch_counter(&self) -> Option<u16> {
        self.entries.iter().find_map(|entry| match entry {
            VolatileCondition::AllySwitch { counter, .. } => Some(*counter),
            _ => None,
        })
    }

    /// Showdown `allyswitch`'s `onStart` (3) and `onRestart` (×3, at most 729): a fresh counter
    /// or the next one, with the duration reset. False when the chance failed (no counter).
    pub fn bump_ally_switch(&mut self, turns: u8) -> u16 {
        for entry in self.entries.iter_mut() {
            if let VolatileCondition::AllySwitch {
                counter,
                turns: left,
            } = entry
            {
                *counter = (*counter * 3).min(729);
                *left = turns;
                return *counter;
            }
        }
        self.entries
            .push(VolatileCondition::AllySwitch { counter: 3, turns });
        3
    }

    /// `onRestart`'s failure: the volatile goes (the move fails with it).
    pub fn remove_ally_switch(&mut self) -> bool {
        let before = self.entries.len();
        self.entries
            .retain(|entry| !matches!(entry, VolatileCondition::AllySwitch { .. }));
        self.entries.len() != before
    }

    /// Showdown `stall` onStart / onRestart: a fresh counter (`start`), or the live one
    /// advanced by `next` with its duration reset.
    pub fn bump_stall(&mut self, start: u16, next: impl FnOnce(u16) -> u16, turns: u8) -> u16 {
        for entry in self.entries.iter_mut() {
            if let VolatileCondition::Stall {
                counter,
                turns: left,
            } = entry
            {
                *counter = next(*counter);
                *left = turns;
                return *counter;
            }
        }
        self.entries.push(VolatileCondition::Stall {
            counter: start,
            turns,
        });
        start
    }

    /// Showdown `addVolatile('snatch')`: like the coat, for the turn; a second is no failure.
    pub fn set_snatch(&mut self) -> bool {
        if self.contains(VolatileConditionKind::Snatch) {
            return false;
        }
        self.entries.push(VolatileCondition::Snatch { turns: 1 });
        true
    }

    /// Showdown `addVolatile('magiccoat')`: the move announces itself and stays for the turn.
    /// A second Magic Coat is no failure (`addVolatile` restarts it: the duration is the same).
    pub fn set_magic_coat(&mut self, prankster_boosted: bool) -> bool {
        if self.contains(VolatileConditionKind::MagicCoat) {
            return false;
        }
        self.entries.push(VolatileCondition::MagicCoat {
            turns: 1,
            prankster_boosted,
        });
        true
    }

    /// Whether the Magic Coat on this Pokémon was Prankster-boosted.
    pub fn magic_coat_prankster(&self) -> bool {
        self.entries.iter().any(|volatile| {
            matches!(
                volatile,
                VolatileCondition::MagicCoat {
                    prankster_boosted: true,
                    ..
                }
            )
        })
    }

    pub fn set_substitute(&mut self, source: PokemonId, hp: u16) {
        self.remove(VolatileConditionKind::Substitute);
        self.entries
            .push(VolatileCondition::Substitute { source, hp });
    }

    pub fn substitute_hp(&self) -> Option<u16> {
        self.entries.iter().find_map(|entry| match entry {
            VolatileCondition::Substitute { hp, .. } => Some(*hp),
            _ => None,
        })
    }

    /// Applies damage to a substitute. Returns `(applied, before, after, broken)` when present.
    pub fn damage_substitute(&mut self, amount: u16) -> Option<(u16, u16, u16, bool)> {
        let index = self
            .entries
            .iter()
            .position(|entry| matches!(entry, VolatileCondition::Substitute { .. }))?;

        let (applied, before, after, broken) = match self.entries.entry_mut(index) {
            VolatileCondition::Substitute { hp, .. } => {
                let before = *hp;
                let applied = amount.min(before);
                *hp -= applied;
                (applied, before, *hp, *hp == 0)
            }
            _ => unreachable!(),
        };

        if broken {
            self.entries.remove(index);
        }

        Some((applied, before, after, broken))
    }
}
