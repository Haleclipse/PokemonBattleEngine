//! The moves observers have seen a Pokémon use or show, with their uses.

use serde::{Deserialize, Serialize};

use crate::ids::{MoveId, PokemonId};
use crate::inline_vec::{InlineVec, IntoIter};
use crate::state::MoveSlotState;
use crate::state::pokemon::MAX_MOVES;

use super::learn::Knowledge;

/// A move observers have seen a Pokémon has (DESIGN.md §47.0 item 13), by the Pokémon itself and
/// the one it was seen as: an Illusion's holder shows its moves as the disguise's, and they are
/// its own once it is unmasked — what it showed in a disguise it left in is believed the
/// disguise's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct KnownMove {
    #[serde(with = "crate::snapshot::wire")]
    pub(super) user: PokemonId,
    #[serde(with = "crate::snapshot::wire")]
    pub(super) shown_as: PokemonId,
    /// Shown in a disguise it still stands in.
    pub(super) worn: bool,
    #[serde(with = "crate::snapshot::wire")]
    pub(super) move_id: MoveId,
    /// The uses seen of it by the Pokémon's own action.
    pub(super) uses: u16,
    pub(super) kind: MoveKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum MoveKind {
    /// One of its own moves.
    Own,
    /// One of the moves it took by Transform, while it stays on the field.
    Transformed,
    /// The move Mimic put in Mimic's place, while it stays on the field.
    Mimicked,
}

impl KnownMove {
    /// What tells one record from another: the uses aside.
    pub(super) fn key(&self) -> (PokemonId, PokemonId, bool, MoveKind, MoveId) {
        (self.user, self.shown_as, self.worn, self.kind, self.move_id)
    }

    /// One of the own moves seen as `shown`'s.
    fn is_own_of(&self, shown: PokemonId) -> bool {
        self.kind == MoveKind::Own && self.shown_as == shown
    }
}

/// The distinct moves `Knowledge::distinct` gathers inline at most.
const DISTINCT_INLINE: usize = 32;

/// `Knowledge::distinct`'s moves: gathered inline, or (beyond `DISTINCT_INLINE`) scanned.
enum Distinct<'a> {
    Gathered(IntoIter<(MoveId, u16), DISTINCT_INLINE>),
    Scanned(Box<dyn Iterator<Item = (MoveId, u16)> + 'a>),
}

impl Iterator for Distinct<'_> {
    type Item = (MoveId, u16);

    fn next(&mut self) -> Option<(MoveId, u16)> {
        match self {
            Self::Gathered(moves) => moves.next(),
            Self::Scanned(moves) => moves.next(),
        }
    }
}

impl Knowledge {
    /// `pokemon` showed `move_id` as one it has now, `uses` of it by its own action: one it took
    /// by Transform is the one it transformed into's too.
    pub(super) fn note_move(&mut self, pokemon: PokemonId, move_id: MoveId, uses: u16) {
        if let Some(into) = self.transformed_into(pokemon) {
            self.bump(pokemon, move_id, MoveKind::Transformed, uses);
            self.bump(into, move_id, MoveKind::Own, 0);
            return;
        }
        let kind = if self.moves.iter().any(|known| {
            known.user == pokemon && known.kind == MoveKind::Mimicked && known.move_id == move_id
        }) {
            MoveKind::Mimicked
        } else {
            MoveKind::Own
        };
        self.bump(pokemon, move_id, kind, uses);
    }

    /// Adds `uses` to `user`'s record of `move_id`, as it is seen now.
    pub(super) fn bump(&mut self, user: PokemonId, move_id: MoveId, kind: MoveKind, uses: u16) {
        let shown_as = self.seen_as(user).unwrap_or(user);
        let worn = shown_as != user;
        match self
            .moves
            .iter_mut()
            .find(|known| known.key() == (user, shown_as, worn, kind, move_id))
        {
            Some(known) => known.uses = known.uses.saturating_add(uses),
            None => self.moves.push(KnownMove {
                user,
                shown_as,
                worn,
                move_id,
                uses,
                kind,
            }),
        }
    }

    /// `pokemon` leaves the field: what it took by Transform or Mimic goes, and what it showed in
    /// a disguise stays the disguise's.
    pub(super) fn moves_leave(&mut self, pokemon: PokemonId) {
        self.moves
            .retain(|known| !(known.user == pokemon && known.kind != MoveKind::Own));
        self.transforms.retain(|(on, _)| *on != pokemon);
        // What it showed in a disguise is the one record of it there may now be two of.
        let mut unworn = false;
        for known in &mut self.moves {
            if known.user == pokemon && known.worn {
                known.worn = false;
                unworn = true;
            }
        }
        if unworn {
            self.merge_moves();
        }
    }

    /// The holder `pokemon`, unmasked where it stands: the moves it showed in the disguise are
    /// its own.
    pub(super) fn unmask_moves(&mut self, pokemon: PokemonId) {
        let mut unworn = false;
        for known in &mut self.moves {
            if known.user == pokemon && known.worn {
                known.shown_as = pokemon;
                known.worn = false;
                unworn = true;
            }
        }
        if unworn {
            self.merge_moves();
        }
    }

    /// One record a move, the first: the uses of the others join it.
    pub(super) fn merge_moves(&mut self) {
        let mut index = 0;
        while index < self.moves.len() {
            let first = self.moves[index];
            let mut other = index + 1;
            while other < self.moves.len() {
                let known = self.moves[other];
                if known.key() == first.key() {
                    self.moves[index].uses = self.moves[index].uses.saturating_add(known.uses);
                    self.moves.remove(other);
                } else {
                    other += 1;
                }
            }
            index += 1;
        }
    }

    /// The Pokémon `pokemon` stands transformed into, as observers saw it.
    pub fn transformed_into(&self, pokemon: PokemonId) -> Option<PokemonId> {
        self.transforms
            .iter()
            .find(|(on, _)| *on == pokemon)
            .map(|(_, into)| *into)
    }

    /// The moves observers know `pokemon` — seen as `shown` — has now (DESIGN.md §47.0 item 13),
    /// each once, in the order they were first seen, with the uses seen of it: those seen as
    /// `shown`'s own, Mimic's in Mimic's place; transformed, those known of the one it took them
    /// from, then those it used that no one had shown. Then those the observer's own took by
    /// Transform from it (`sees`: whether the observer is on the side of the one that took them).
    pub fn moves_seen<'s>(
        &'s self,
        pokemon: PokemonId,
        shown: PokemonId,
        sees: impl Fn(PokemonId) -> bool + Copy + 's,
    ) -> impl Iterator<Item = (MoveId, u16)> + 's {
        let into = self.transformed_into(pokemon);
        let mimicked = self
            .moves
            .iter()
            .find(|known| known.user == pokemon && known.kind == MoveKind::Mimicked)
            .filter(|_| into.is_none());
        let owner = into.unwrap_or(shown);
        let listed = self
            .distinct(owner)
            .map(move |(move_id, uses)| match (into, mimicked) {
                (Some(_), _) => (move_id, self.uses(pokemon, move_id, MoveKind::Transformed)),
                (None, Some(mimic)) if move_id == MoveId::MIMIC => (mimic.move_id, mimic.uses),
                _ => (move_id, uses),
            });
        let extra = self
            .moves
            .iter()
            .filter(move |known| {
                known.user == pokemon
                    && match into {
                        Some(into) => {
                            known.kind == MoveKind::Transformed
                                && !self.distinct(into).any(|(id, _)| id == known.move_id)
                        }
                        None => {
                            known.kind == MoveKind::Mimicked
                                && !self.distinct(owner).any(|(id, _)| id == MoveId::MIMIC)
                        }
                    }
            })
            .map(|known| (known.move_id, known.uses));
        let listed_or_extra = move |move_id: MoveId| {
            self.distinct(owner).any(|(id, _)| id == move_id)
                || self.moves.iter().any(|known| {
                    known.user == pokemon && known.kind != MoveKind::Own && known.move_id == move_id
                })
        };
        let copied = self
            .copied
            .iter()
            .enumerate()
            .filter(move |(index, (by, into, move_id))| {
                *into == owner
                    && sees(*by)
                    && !listed_or_extra(*move_id)
                    && !self.copied[..*index]
                        .iter()
                        .any(|(earlier, of, id)| of == into && id == move_id && sees(*earlier))
            })
            .map(|(_, (_, _, move_id))| (*move_id, 0));
        listed.chain(extra).chain(copied)
    }

    /// Whether the observer (`sees`, as for `moves_seen`) saw all of `pokemon`'s moves: one of its
    /// own took them by Transform.
    pub fn moves_copied_by(&self, pokemon: PokemonId, sees: impl Fn(PokemonId) -> bool) -> bool {
        self.copied
            .iter()
            .any(|(by, into, _)| *into == pokemon && sees(*by))
    }

    /// The own moves seen as `shown`'s, each once, in the order first seen, their uses summed
    /// (a disguise's and its holder's): gathered in one pass over the moves seen — a view reads
    /// them for every Pokémon at every request (DESIGN.md §48.5 item 16). More than
    /// `DISTINCT_INLINE` distinct ones (beyond any battle: a Pokémon shows eight at most,
    /// Sketch's included) are scanned for instead.
    fn distinct(&self, shown: PokemonId) -> Distinct<'_> {
        let mut gathered: InlineVec<(MoveId, u16), DISTINCT_INLINE> = InlineVec::new();
        for known in self.moves.iter().filter(|known| known.is_own_of(shown)) {
            if let Some((_, uses)) = gathered.iter_mut().find(|(id, _)| *id == known.move_id) {
                *uses = uses.saturating_add(known.uses);
            } else if gathered.len() == DISTINCT_INLINE {
                return Distinct::Scanned(Box::new(self.distinct_scan(shown)));
            } else {
                gathered.push((known.move_id, known.uses));
            }
        }
        debug_assert!(
            gathered.iter().copied().eq(self.distinct_scan(shown)),
            "the gathered moves of {shown:?} are not the scan's"
        );
        Distinct::Gathered(gathered.into_iter())
    }

    /// `distinct` by a scan of the moves seen for each one.
    fn distinct_scan(&self, shown: PokemonId) -> impl Iterator<Item = (MoveId, u16)> + '_ {
        let of = move |known: &KnownMove| known.is_own_of(shown);
        self.moves
            .iter()
            .enumerate()
            .filter(move |(index, known)| {
                of(known)
                    && !self.moves[..*index]
                        .iter()
                        .any(|earlier| of(earlier) && earlier.move_id == known.move_id)
            })
            .map(move |(_, known)| {
                let uses = self
                    .moves
                    .iter()
                    .filter(|other| of(other) && other.move_id == known.move_id)
                    .fold(0u16, |uses, other| uses.saturating_add(other.uses));
                (known.move_id, uses)
            })
    }

    /// The uses seen of `pokemon`'s `move_id` of `kind`, whatever it was seen as.
    fn uses(&self, pokemon: PokemonId, move_id: MoveId, kind: MoveKind) -> u16 {
        self.moves
            .iter()
            .filter(|known| known.user == pokemon && known.kind == kind && known.move_id == move_id)
            .fold(0u16, |uses, known| uses.saturating_add(known.uses))
    }

    /// `observed_uses` of each of `slots` (a Pokémon's, four at most), in one pass over the moves
    /// seen: a view reads them for every Pokémon its observer knows, at every request.
    pub fn observed_slot_uses(
        &self,
        pokemon: PokemonId,
        slots: &[MoveSlotState],
    ) -> [u16; MAX_MOVES] {
        let transformed = self.transformed_into(pokemon).is_some();
        let mut own = [0u16; MAX_MOVES];
        let mut mimicked: [Option<u16>; MAX_MOVES] = [None; MAX_MOVES];
        let mut copied = [0u16; MAX_MOVES];
        for known in self.moves.iter().filter(|known| known.user == pokemon) {
            for (index, slot) in slots.iter().enumerate() {
                if slot.move_id != known.move_id {
                    continue;
                }
                match known.kind {
                    MoveKind::Own => own[index] = own[index].saturating_add(known.uses),
                    MoveKind::Mimicked => {
                        mimicked[index] =
                            Some(mimicked[index].unwrap_or(0).saturating_add(known.uses));
                    }
                    MoveKind::Transformed => {
                        copied[index] = copied[index].saturating_add(known.uses);
                    }
                }
            }
        }
        let mut uses = [0u16; MAX_MOVES];
        for (index, slot) in slots.iter().enumerate() {
            uses[index] = if transformed {
                copied[index]
            } else {
                mimicked[index].unwrap_or(own[index])
            };
            debug_assert_eq!(
                uses[index],
                self.observed_uses(pokemon, slot.move_id),
                "the uses of {pokemon:?}'s {:?}",
                slot.move_id
            );
        }
        uses
    }

    /// The uses everyone saw `pokemon` make of `move_id`, one of the moves it has now: its own,
    /// Mimic's, or one it took by Transform.
    pub fn observed_uses(&self, pokemon: PokemonId, move_id: MoveId) -> u16 {
        let kind = if self.transformed_into(pokemon).is_some() {
            MoveKind::Transformed
        } else if self.moves.iter().any(|known| {
            known.user == pokemon && known.kind == MoveKind::Mimicked && known.move_id == move_id
        }) {
            MoveKind::Mimicked
        } else {
            MoveKind::Own
        };
        self.uses(pokemon, move_id, kind)
    }
}
