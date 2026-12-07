//! A Pokémon's in-battle stats and stat stages, and the raises a Pokémon keeps for later.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BattleStats {
    pub attack: u16,
    pub defense: u16,
    pub special_attack: u16,
    pub special_defense: u16,
    pub speed: u16,
}

impl BattleStats {
    /// One of the five in-battle stats (`None` for accuracy / evasion).
    pub const fn get(&self, stat: Stat) -> Option<u16> {
        match stat {
            Stat::Attack => Some(self.attack),
            Stat::Defense => Some(self.defense),
            Stat::SpecialAttack => Some(self.special_attack),
            Stat::SpecialDefense => Some(self.special_defense),
            Stat::Speed => Some(self.speed),
            Stat::Accuracy | Stat::Evasion => None,
        }
    }

    pub fn set(&mut self, stat: Stat, value: u16) {
        match stat {
            Stat::Attack => self.attack = value,
            Stat::Defense => self.defense = value,
            Stat::SpecialAttack => self.special_attack = value,
            Stat::SpecialDefense => self.special_defense = value,
            Stat::Speed => self.speed = value,
            Stat::Accuracy | Stat::Evasion => {}
        }
    }
}

impl Default for BattleStats {
    fn default() -> Self {
        Self {
            attack: 100,
            defense: 100,
            special_attack: 100,
            special_defense: 100,
            speed: 100,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Stat {
    Attack,
    Defense,
    SpecialAttack,
    SpecialDefense,
    Speed,
    Accuracy,
    Evasion,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatStages {
    pub attack: i8,
    pub defense: i8,
    pub special_attack: i8,
    pub special_defense: i8,
    pub speed: i8,
    pub accuracy: i8,
    pub evasion: i8,
}

impl StatStages {
    pub fn get(&self, stat: Stat) -> i8 {
        match stat {
            Stat::Attack => self.attack,
            Stat::Defense => self.defense,
            Stat::SpecialAttack => self.special_attack,
            Stat::SpecialDefense => self.special_defense,
            Stat::Speed => self.speed,
            Stat::Accuracy => self.accuracy,
            Stat::Evasion => self.evasion,
        }
    }

    pub fn set(&mut self, stat: Stat, value: i8) {
        let slot = match stat {
            Stat::Attack => &mut self.attack,
            Stat::Defense => &mut self.defense,
            Stat::SpecialAttack => &mut self.special_attack,
            Stat::SpecialDefense => &mut self.special_defense,
            Stat::Speed => &mut self.speed,
            Stat::Accuracy => &mut self.accuracy,
            Stat::Evasion => &mut self.evasion,
        };
        *slot = value;
    }
}

/// Raises kept to be copied later (Opportunist's `effectState.boosts`): by stat, in the order
/// the stats first came, each the sum of what was kept of it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptRaises {
    #[serde(with = "crate::snapshot::wire")]
    pub(super) raises: [Option<(Stat, i8)>; 7],
}

impl KeptRaises {
    /// Keep `stages` more of `stat`.
    pub fn add(&mut self, stat: Stat, stages: i8) {
        for slot in &mut self.raises {
            match slot {
                Some((kept, sum)) if *kept == stat => {
                    *sum = sum.saturating_add(stages);
                    return;
                }
                None => {
                    *slot = Some((stat, stages));
                    return;
                }
                Some(_) => {}
            }
        }
    }

    /// The raises kept, in order, leaving none.
    pub fn take(&mut self) -> Vec<(Stat, i8)> {
        std::mem::take(&mut self.raises)
            .into_iter()
            .flatten()
            .collect()
    }

    pub fn is_empty(&self) -> bool {
        self.raises[0].is_none()
    }
}
