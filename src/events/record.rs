//! One event of a battle, rendered for every observer at once (DESIGN.md §48.4.5): one stream,
//! each observer's copy taken as it is read (§48.4.3 question 2).

use crate::view::Observer;

use super::battle_event::BattleEvent;

/// Whether a battle records its public events (DESIGN.md §48.4.5): off unless asked for, so that
/// a battle no one reads the events of pays nothing for them. The trace's mode does not change
/// it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[cfg_attr(not(feature = "internals"), non_exhaustive)]
pub enum EventMode {
    #[default]
    Off,
    On,
}

/// What one observer sees of a record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sight {
    /// The event as it is.
    Full,
    /// One of the record's other renderings.
    Version(u8),
    Nothing,
}

/// One event, with what each observer sees of it: the omniscient eye the event as it is; a player
/// and a spectator the same, another rendering (a foe's HP as the format shares it, an
/// Illusion's disguise), or nothing (a volatile no line shows).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventRecord {
    seq: u32,
    turn: u32,
    event: BattleEvent,
    /// P1's, P2's and a spectator's.
    sights: [Sight; 3],
    /// The renderings that differ from `event`, each once.
    versions: Vec<BattleEvent>,
}

impl EventRecord {
    /// The record of `event`, which `seen` renders for P1, P2 and a spectator.
    pub(crate) fn new(
        seq: u32,
        turn: u32,
        event: BattleEvent,
        seen: [Option<BattleEvent>; 3],
    ) -> Self {
        let mut versions: Vec<BattleEvent> = Vec::new();
        let sights = seen.map(|rendering| match rendering {
            None => Sight::Nothing,
            Some(rendering) if rendering == event => Sight::Full,
            Some(rendering) => {
                let index = match versions.iter().position(|version| *version == rendering) {
                    Some(index) => index,
                    None => {
                        versions.push(rendering);
                        versions.len() - 1
                    }
                };
                Sight::Version(index as u8)
            }
        });
        Self {
            seq,
            turn,
            event,
            sights,
            versions,
        }
    }

    /// The record's place in the battle's stream, from 0.
    pub fn seq(&self) -> u32 {
        self.seq
    }

    /// The turn it happened in: the last one started (0 before the first).
    pub fn turn(&self) -> u32 {
        self.turn
    }

    /// The event as `observer` sees it; `None` where it sees nothing of it.
    #[must_use]
    pub fn seen_by(&self, observer: Observer) -> Option<&BattleEvent> {
        let sight = match observer {
            Observer::Side(side) => self.sights[side.index()],
            Observer::Spectator => self.sights[2],
        };
        match sight {
            Sight::Full => Some(&self.event),
            Sight::Version(index) => Some(&self.versions[usize::from(index)]),
            Sight::Nothing => None,
        }
    }

    /// The event as it is, every hidden thing included: for trusted hosts, research and AI
    /// alone, as `BattleEngine::omniscient_view`.
    #[must_use]
    pub fn omniscient(&self) -> &BattleEvent {
        &self.event
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::PokemonAt;
    use crate::ids::{PokemonId, SideId};

    fn fainted(pokemon: u8) -> BattleEvent {
        BattleEvent::Fainted {
            pokemon: PokemonAt {
                pokemon: PokemonId(pokemon),
                at: None,
            },
        }
    }

    #[test]
    fn each_observer_reads_its_rendering_and_equal_ones_are_kept_once() {
        let record = EventRecord::new(
            3,
            1,
            fainted(0),
            [Some(fainted(0)), Some(fainted(7)), Some(fainted(7))],
        );
        assert_eq!(
            record.seen_by(Observer::Side(SideId::P1)),
            Some(&fainted(0))
        );
        assert_eq!(
            record.seen_by(Observer::Side(SideId::P2)),
            Some(&fainted(7))
        );
        assert_eq!(record.seen_by(Observer::Spectator), Some(&fainted(7)));
        assert_eq!(record.omniscient(), &fainted(0));
        assert_eq!(record.versions.len(), 1);
        assert_eq!((record.seq(), record.turn()), (3, 1));

        let private = EventRecord::new(0, 0, fainted(0), [Some(fainted(0)), None, None]);
        assert_eq!(private.seen_by(Observer::Spectator), None);
        assert!(private.versions.is_empty());
    }
}
