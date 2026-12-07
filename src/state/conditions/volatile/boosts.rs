//! `VolatileState`'s volatiles that boost or lighten the holder: Helping Hand, Quark Drive and
//! Protosynthesis, Dragon Cheer, Autotomize, Stockpile.

use super::kinds::{VolatileCondition, VolatileConditionKind};
use super::volatile_state::VolatileState;

impl VolatileState {
    /// Showdown `helpinghand` onStart (×1.5) / onRestart (`multiplier *= 1.5`).
    pub fn add_helping_hand(&mut self) {
        for entry in self.entries.iter_mut() {
            if let VolatileCondition::HelpingHand { multiplier } = entry {
                *multiplier = *multiplier * 3 / 2;
                return;
            }
        }
        self.entries
            .push(VolatileCondition::HelpingHand { multiplier: 6144 });
    }

    pub fn helping_hand_multiplier(&self) -> Option<u32> {
        self.entries.iter().find_map(|entry| match entry {
            VolatileCondition::HelpingHand { multiplier } => Some(*multiplier),
            _ => None,
        })
    }

    /// Quark Drive's or Protosynthesis's volatile (`kind`) with the stat it raises, started by
    /// Booster Energy or not; false when the holder already has it (`addVolatile` fails: the
    /// stat stays the one picked first) or `kind` is neither.
    pub fn set_paradox_boost(
        &mut self,
        kind: VolatileConditionKind,
        best: crate::state::Stat,
        from_booster: bool,
    ) -> bool {
        let entry = match kind {
            VolatileConditionKind::QuarkDrive => {
                VolatileCondition::QuarkDrive { best, from_booster }
            }
            VolatileConditionKind::Protosynthesis => {
                VolatileCondition::Protosynthesis { best, from_booster }
            }
            _ => return false,
        };
        if self.contains(kind) {
            return false;
        }
        self.entries.push(entry);
        true
    }

    /// The stat Quark Drive or Protosynthesis raises, with the volatile, while it does.
    pub fn paradox_boost(&self) -> Option<(VolatileConditionKind, crate::state::Stat)> {
        self.entries.iter().find_map(|entry| match entry {
            VolatileCondition::QuarkDrive { best, .. } => {
                Some((VolatileConditionKind::QuarkDrive, *best))
            }
            VolatileCondition::Protosynthesis { best, .. } => {
                Some((VolatileConditionKind::Protosynthesis, *best))
            }
            _ => None,
        })
    }

    /// Whether the Quark Drive or Protosynthesis volatile came from Booster Energy.
    pub fn paradox_boost_from_booster(&self) -> bool {
        self.entries.iter().any(|entry| {
            matches!(
                entry,
                VolatileCondition::QuarkDrive {
                    from_booster: true,
                    ..
                } | VolatileCondition::Protosynthesis {
                    from_booster: true,
                    ..
                }
            )
        })
    }

    /// Dragon Cheer adding `stages`; false when already there.
    pub fn set_dragon_cheer(&mut self, stages: u8) -> bool {
        if self.contains(VolatileConditionKind::DragonCheer) {
            return false;
        }
        self.entries.push(VolatileCondition::DragonCheer { stages });
        true
    }

    /// The critical-hit stages Dragon Cheer adds (0 without it).
    pub fn dragon_cheer_stages(&self) -> u8 {
        self.entries
            .iter()
            .find_map(|entry| match entry {
                VolatileCondition::DragonCheer { stages } => Some(*stages),
                _ => None,
            })
            .unwrap_or(0)
    }

    /// Stockpile's layers (0 without one).
    /// How many times Autotomize took 100 kg off the holder (0 without it).
    pub fn autotomize_count(&self) -> u8 {
        self.entries
            .iter()
            .find_map(|entry| match entry {
                VolatileCondition::Autotomize { count } => Some(*count),
                _ => None,
            })
            .unwrap_or(0)
    }

    /// Autotomize once more (the first one starts it): `lighter` counts another 100 kg off.
    pub fn add_autotomize(&mut self, lighter: bool) {
        for entry in self.entries.iter_mut() {
            if let VolatileCondition::Autotomize { count } = entry {
                *count += u8::from(lighter);
                return;
            }
        }
        self.entries.push(VolatileCondition::Autotomize {
            count: u8::from(lighter),
        });
    }

    /// Gen 6+ Transform: the holder's Autotomize count becomes `count` (none at 0).
    pub fn set_autotomize_count(&mut self, count: u8) {
        self.remove(VolatileConditionKind::Autotomize);
        if count > 0 {
            self.entries.push(VolatileCondition::Autotomize { count });
        }
    }

    pub fn stockpile_layers(&self) -> u8 {
        self.entries
            .iter()
            .find_map(|entry| match entry {
                VolatileCondition::Stockpile { layers, .. } => Some(*layers),
                _ => None,
            })
            .unwrap_or(0)
    }

    /// One more Stockpile layer (the first one starts it); returns the layers.
    pub fn add_stockpile_layer(&mut self) -> u8 {
        for entry in self.entries.iter_mut() {
            if let VolatileCondition::Stockpile { layers, .. } = entry {
                *layers += 1;
                return *layers;
            }
        }
        self.entries.push(VolatileCondition::Stockpile {
            layers: 1,
            defense: 0,
            special_defense: 0,
        });
        1
    }

    /// Stockpile's end will take back one more stage of `defense` / `special_defense`.
    pub fn count_stockpile_stages(&mut self, defense: bool, special_defense: bool) {
        for entry in self.entries.iter_mut() {
            if let VolatileCondition::Stockpile {
                defense: def,
                special_defense: spd,
                ..
            } = entry
            {
                *def -= i8::from(defense);
                *spd -= i8::from(special_defense);
            }
        }
    }

    /// Removes Stockpile; the stages its end takes back (Defense, Special Defense).
    pub fn take_stockpile(&mut self) -> Option<(i8, i8)> {
        let taken = self.entries.iter().find_map(|entry| match entry {
            VolatileCondition::Stockpile {
                defense,
                special_defense,
                ..
            } => Some((*defense, *special_defense)),
            _ => None,
        })?;
        self.remove(VolatileConditionKind::Stockpile);
        Some(taken)
    }
}
