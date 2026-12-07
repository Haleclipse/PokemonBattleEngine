//! `VolatileState`'s volatiles that mark the holder: a marker without state of its own, Zen Mode,
//! Nightmare, infatuation, Leech Seed, Pursuit's and Fling's marks, and the turn's markers
//! (Chilly Reception, a turn-start move, Me First, the sure hit, a flinch).

use crate::ids::{ItemId, PokemonId, PositionId};

use super::kinds::{VolatileCondition, VolatileConditionKind};
use super::volatile_state::VolatileState;

impl VolatileState {
    /// Zen Mode's volatile (`addVolatile('zenmode')`): false when the holder already has it
    /// (Showdown's `addVolatile` then runs no `onStart`, so the forme stays as it is).
    pub fn set_zen_mode(&mut self) -> bool {
        if self.contains(VolatileConditionKind::ZenMode) {
            return false;
        }
        self.entries.push(VolatileCondition::ZenMode);
        true
    }

    /// Nightmare; false when already having one.
    pub fn set_nightmare(&mut self) -> bool {
        if self.contains(VolatileConditionKind::Nightmare) {
            return false;
        }
        self.entries.push(VolatileCondition::Nightmare);
        true
    }

    /// A volatile without state of its own (Salt Cure, Tar Shot, Defense Curl, Aqua Ring,
    /// Gastro Acid, Sparkling Aria's mark); false
    /// when already there.
    pub fn set_marker(&mut self, kind: VolatileConditionKind) -> bool {
        let entry = match kind {
            VolatileConditionKind::SaltCure => VolatileCondition::SaltCure,
            VolatileConditionKind::TarShot => VolatileCondition::TarShot,
            VolatileConditionKind::Unburden => VolatileCondition::Unburden,
            VolatileConditionKind::DefenseCurl => VolatileCondition::DefenseCurl,
            VolatileConditionKind::AquaRing => VolatileCondition::AquaRing,
            VolatileConditionKind::PowerTrick => VolatileCondition::PowerTrick,
            VolatileConditionKind::GastroAcid => VolatileCondition::GastroAcid,
            VolatileConditionKind::FocusEnergy => VolatileCondition::FocusEnergy,
            VolatileConditionKind::Charge => VolatileCondition::Charge,
            VolatileConditionKind::NoRetreat => VolatileCondition::NoRetreat,
            VolatileConditionKind::Minimize => VolatileCondition::Minimize,
            VolatileConditionKind::Roost => VolatileCondition::Roost,
            VolatileConditionKind::ZenMode => VolatileCondition::ZenMode,
            VolatileConditionKind::Commanding => VolatileCondition::Commanding,
            VolatileConditionKind::Commanded => VolatileCondition::Commanded,
            VolatileConditionKind::Powder => VolatileCondition::Powder,
            VolatileConditionKind::Electrify => VolatileCondition::Electrify,
            VolatileConditionKind::Foresight => VolatileCondition::Foresight,
            VolatileConditionKind::MiracleEye => VolatileCondition::MiracleEye,
            VolatileConditionKind::SmackDown => VolatileCondition::SmackDown,
            VolatileConditionKind::FlashFire => VolatileCondition::FlashFire,
            VolatileConditionKind::SparklingAria => VolatileCondition::SparklingAria,
            VolatileConditionKind::DestinyBond => VolatileCondition::DestinyBond,
            VolatileConditionKind::Grudge => VolatileCondition::Grudge,
            VolatileConditionKind::Spotlight => VolatileCondition::Spotlight,
            VolatileConditionKind::Torment => VolatileCondition::Torment,
            VolatileConditionKind::Imprison => VolatileCondition::Imprison,
            VolatileConditionKind::LockedOn => VolatileCondition::LockedOn,
            VolatileConditionKind::Curse => VolatileCondition::Curse,
            VolatileConditionKind::GlaiveRush => VolatileCondition::GlaiveRush,
            VolatileConditionKind::Truant => VolatileCondition::Truant,
            _ => return false,
        };
        if self.contains(kind) {
            return false;
        }
        self.entries.push(entry);
        true
    }

    /// Pursuit's mark (`addVolatile('pursuit')`, then `sources.push`): `source` joins the
    /// holder's pursuers.
    pub fn mark_pursuit(&mut self, source: PokemonId) -> bool {
        for entry in self.entries.iter_mut() {
            if let VolatileCondition::Pursuit { sources } = entry {
                return match sources.iter_mut().find(|slot| slot.is_none()) {
                    Some(slot) => {
                        *slot = Some(source);
                        true
                    }
                    None => false,
                };
            }
        }
        self.entries.push(VolatileCondition::Pursuit {
            sources: [Some(source), None, None],
        });
        true
    }

    /// The holder's pursuers, in marking order.
    pub fn pursuers(&self) -> Vec<PokemonId> {
        self.entries
            .iter()
            .find_map(|entry| match entry {
                VolatileCondition::Pursuit { sources } => {
                    Some(sources.iter().flatten().copied().collect())
                }
                _ => None,
            })
            .unwrap_or_default()
    }

    /// Fling's mark: the holder threw `item` and loses it at the next `Update`.
    pub fn set_fling(&mut self, item: ItemId) {
        self.remove(VolatileConditionKind::Fling);
        self.entries.push(VolatileCondition::Fling { item });
    }

    /// The item Fling's mark says the holder threw.
    pub fn flung_item(&self) -> Option<ItemId> {
        self.entries.iter().find_map(|entry| match entry {
            VolatileCondition::Fling { item } => Some(*item),
            _ => None,
        })
    }

    /// Infatuated with `source`; false when already infatuated.
    pub fn set_attract(&mut self, source: PokemonId) -> bool {
        if self.contains(VolatileConditionKind::Attract) {
            return false;
        }
        self.entries.push(VolatileCondition::Attract { source });
        true
    }

    /// Chilly Reception's announcement for the turn (`addVolatile('chillyreception')`).
    pub fn set_chilly_reception(&mut self) -> bool {
        self.set_turn_start(VolatileConditionKind::ChillyReception)
    }

    /// A move's turn-start volatile (`priorityChargeCallback` / `beforeTurnCallback`: Chilly
    /// Reception, Focus Punch, Beak Blast, Shell Trap), for the turn; false when already there.
    pub fn set_turn_start(&mut self, kind: VolatileConditionKind) -> bool {
        if self.contains(kind) {
            return false;
        }
        let entry = match kind {
            VolatileConditionKind::ChillyReception => {
                VolatileCondition::ChillyReception { turns: 1 }
            }
            VolatileConditionKind::FocusPunch => VolatileCondition::FocusPunch {
                lost_focus: false,
                turns: 1,
            },
            VolatileConditionKind::BeakBlast => VolatileCondition::BeakBlast { turns: 1 },
            VolatileConditionKind::ShellTrap => VolatileCondition::ShellTrap {
                got_hit: false,
                turns: 1,
            },
            VolatileConditionKind::Counter => VolatileCondition::Counter { turns: 1 },
            VolatileConditionKind::MirrorCoat => VolatileCondition::MirrorCoat { turns: 1 },
            _ => return false,
        };
        self.entries.push(entry);
        true
    }

    /// Showdown `addVolatile('toxic')`: fails while one is already there.
    pub fn set_sure_hit(&mut self) -> bool {
        if self.contains(VolatileConditionKind::SureHit) {
            return false;
        }
        self.entries.push(VolatileCondition::SureHit { turns: 1 });
        true
    }

    /// Showdown `addVolatile('mefirst')`: the boost marker for the move Me First calls.
    pub fn set_me_first(&mut self) -> bool {
        if self.contains(VolatileConditionKind::MeFirst) {
            return false;
        }
        self.entries.push(VolatileCondition::MeFirst { turns: 1 });
        true
    }

    pub fn set_leech_seed(&mut self, source: PokemonId, source_position: PositionId) -> bool {
        if self.contains(VolatileConditionKind::LeechSeed) {
            return false;
        }
        self.entries.push(VolatileCondition::LeechSeed {
            source,
            source_position,
        });
        true
    }

    pub fn leech_seed_source_position(&self) -> Option<PositionId> {
        self.entries.iter().find_map(|entry| match entry {
            VolatileCondition::LeechSeed {
                source_position, ..
            } => Some(*source_position),
            _ => None,
        })
    }

    pub fn set_flinch(&mut self, source: PokemonId) {
        self.remove(VolatileConditionKind::Flinch);
        self.entries.push(VolatileCondition::Flinch { source });
    }
}
