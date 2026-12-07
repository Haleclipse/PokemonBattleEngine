//! `Knowledge`: what the battle has shown, taken in disclosure by disclosure (`learn`), and the
//! team preview.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::ids::{MoveId, PokemonId};
use crate::state::conditions::VolatileConditionKind;
use crate::state::preview::TeamPreview;

use super::disclosure::Disclosure;
use super::moves::{KnownMove, MoveKind};
use super::revealed::{Part, Revealed, Worn};
use super::sightings::Sighting;
use super::volatiles::VolatileVisibility;

/// What the battle has shown so far.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Knowledge {
    /// The Pokémon seen on the field, in the order they first came.
    #[serde(with = "crate::snapshot::wire")]
    pub(super) appeared: Vec<PokemonId>,
    /// What was last seen of each Pokémon that has left the field, by the one seen.
    #[serde(with = "crate::snapshot::wire")]
    pub(super) sightings: Vec<(PokemonId, Sighting)>,
    /// The Pokémon on the field, each with the one it is seen as: what happens to them is seen
    /// as it happens, not through a sighting.
    #[serde(with = "crate::snapshot::wire")]
    pub(super) on_field: Vec<(PokemonId, PokemonId)>,
    /// The Pokémon seen fainting, by the one seen, until seen again.
    #[serde(with = "crate::snapshot::wire")]
    pub(super) fainted: Vec<PokemonId>,
    /// The abilities and items seen, by the Pokémon seen.
    #[serde(with = "crate::snapshot::wire")]
    pub(super) revealed: Vec<(PokemonId, Revealed)>,
    /// The Illusion holders standing in a disguise that have shown something in it.
    pub(super) worn: Vec<Worn>,
    /// The moves seen, in the order they were first seen.
    pub(super) moves: Vec<KnownMove>,
    /// The Pokémon standing transformed, each with the one it transformed into.
    #[serde(with = "crate::snapshot::wire")]
    pub(super) transforms: Vec<(PokemonId, PokemonId)>,
    /// The moves a Pokémon took by Transform, which its side alone saw (its requests list them):
    /// the one that transformed, the one it transformed into, the move.
    #[serde(with = "crate::snapshot::wire")]
    pub(super) copied: Vec<(PokemonId, PokemonId, MoveId)>,
    /// The volatiles seen on the Pokémon on the field, by the Pokémon itself.
    #[serde(with = "crate::snapshot::wire")]
    pub(super) volatiles: Vec<(PokemonId, VolatileConditionKind)>,
    /// Those a Pokémon had as it last left the field, for a Baton Pass to hand on.
    #[serde(with = "crate::snapshot::wire")]
    pub(super) left_with: Vec<(PokemonId, VolatileConditionKind)>,
    /// What the team preview showed (DESIGN.md §47.0 item 14), set once as the battle starts.
    #[serde(with = "crate::snapshot::option_arc")]
    pub(super) preview: Option<Arc<TeamPreview>>,
    /// The Pokémon whose moves an open team sheet showed, all of them.
    #[serde(with = "crate::snapshot::wire")]
    pub(super) sheets: Vec<PokemonId>,
}

impl Knowledge {
    /// Takes in what `disclosure` shows, the volatiles as `visibility` says they are seen.
    pub fn learn(&mut self, disclosure: Disclosure, visibility: &VolatileVisibility) {
        match disclosure {
            // Two of one Pokémon on the field at once tell the observers that one is an
            // Illusion's holder, but not which (both came in as it): each stays what it showed.
            Disclosure::Appeared { pokemon, seen_as } => {
                if !self.appeared.contains(&seen_as) {
                    self.appeared.push(seen_as);
                }
                // Unmasked where it stands, the holder takes back what it showed in the
                // disguise; coming in, a Pokémon's ability is its own.
                if let Some(&(_, disguise)) = self
                    .on_field
                    .iter()
                    .find(|(on, seen)| *on == pokemon && *seen != seen_as)
                {
                    self.unmask(pokemon);
                    self.unmask_moves(pokemon);
                    // The Tera the disguise showed was the holder's (its details show the
                    // holder's own; a side Terastallizes once): the disguise is believed
                    // Terastallized no more, as Showdown's client has it (`replace`).
                    if let Some(seen) = self.sighting_mut(disguise) {
                        seen.terastallized = None;
                    }
                } else {
                    self.ability_back(seen_as);
                }
                // A stay begins (an Illusion broken where it stands goes on with its own).
                self.left_with.retain(|(on, _)| *on != pokemon);
                // Seen again, standing: not fainted — one seen fainting was an Illusion's holder
                // in its guise (R-M10-47). Its sighting stays: under a disguise that breaks, the
                // one it shows was not seen, and what was seen of it holds.
                self.fainted.retain(|seen| *seen != seen_as);
                self.on_field.retain(|(on, _)| *on != pokemon);
                self.on_field.push((pokemon, seen_as));
            }
            // What was seen of the disguise as itself holds; of one never seen so, what it
            // showed — not what it is, off the field, which no one saw (R-M11-270).
            Disclosure::Unmasked {
                holder,
                disguise,
                shown,
            } => {
                if self.sighting(disguise).is_none() {
                    self.sightings.push((disguise, shown));
                }
                self.learn(
                    Disclosure::Appeared {
                        pokemon: holder,
                        seen_as: holder,
                    },
                    visibility,
                );
            }
            Disclosure::Left {
                pokemon,
                seen_as,
                sighting,
            } => {
                self.leave_disguised(pokemon);
                self.moves_leave(pokemon);
                self.volatiles_leave(pokemon);
                self.on_field.retain(|(on, _)| *on != pokemon);
                match self.sighting_mut(seen_as) {
                    Some(seen) => *seen = sighting,
                    None => self.sightings.push((seen_as, sighting)),
                }
                self.ability_back(seen_as);
            }
            Disclosure::Fainted(pokemon, sighting) => {
                let seen = self.seen_as(pokemon).unwrap_or(pokemon);
                // It is last seen as it fell, as one leaving is (its Tera, which a Revival
                // Blessing that brings it back finds as it was; R-M11-82). In another's guise, it
                // is that one the observers saw fall, as it showed itself — they cannot tell; its
                // wearer's level, as Showdown's client keeps it (R-M11-270).
                match self.sighting_mut(seen) {
                    Some(last) => *last = sighting,
                    None => self.sightings.push((seen, sighting)),
                }
                self.leave_disguised(pokemon);
                self.moves_leave(pokemon);
                self.volatiles_leave(pokemon);
                self.on_field.retain(|(on, _)| *on != pokemon);
                if !self.fainted.contains(&seen) {
                    self.fainted.push(seen);
                }
                // A faint clears its volatiles as leaving does (`clearVolatile`): an ability
                // Transform gave it is gone — one a Revival Blessing brings back has its own
                // (R-M10-54).
                self.ability_back(seen);
            }
            // Seen now, off the field, with its HP and no status: what was seen of it before it
            // fainted holds otherwise. One never seen leaving — it fainted on the field — is seen
            // so for the first time: in another's guise as it comes back, it must not show what
            // the guise takes (R-M11-50).
            Disclosure::Revived(pokemon, sighting) => {
                self.fainted.retain(|seen| *seen != pokemon);
                match self.sighting_mut(pokemon) {
                    Some(seen) => {
                        seen.hp = sighting.hp;
                        seen.status = None;
                    }
                    None => self.sightings.push((pokemon, sighting)),
                }
            }
            // Off the field, on what was seen of whom the line names: an Illusion's holder that
            // went out disguised is cured as its disguise (R-M11-51).
            Disclosure::Cured { pokemon, seen_as } => {
                if !self.is_on_field(pokemon)
                    && let Some(seen) = self.sighting_mut(seen_as)
                {
                    seen.status = None;
                }
            }
            Disclosure::FormeShown {
                pokemon,
                species,
                keeps_ability,
            } => {
                if !self.is_on_field(pokemon)
                    && let Some(seen) = self.sighting_mut(pokemon)
                {
                    seen.species = Some(species);
                }
                // A forme for good brings its own ability (`baseAbility`), unnamed — but
                // Disguise's and Ice Face's, which leave it (R-M10-40).
                if !keeps_ability {
                    self.revealed_mut(pokemon, Part::Ability).own_ability = None;
                }
            }
            // What a Pokémon on the field shows is the one it is seen as's (an Illusion's
            // disguise's).
            Disclosure::AbilityShown(pokemon, ability) => {
                let seen = self.revealed_mut(pokemon, Part::Ability);
                seen.ability = Some(ability);
                seen.copied_from = None;
                if !seen.ability_changed {
                    seen.own_ability = Some(ability);
                }
            }
            Disclosure::OwnAbilityShown(pokemon, ability) => {
                let seen = self.revealed_mut(pokemon, Part::Ability);
                seen.ability = Some(ability);
                seen.own_ability = Some(ability);
                seen.ability_changed = false;
                seen.copied_from = None;
            }
            Disclosure::AbilityChanged(pokemon) => {
                let seen = self.revealed_mut(pokemon, Part::Ability);
                seen.ability = None;
                seen.ability_changed = true;
                seen.copied_from = None;
            }
            // The old one is its own while unchanged since it came in.
            Disclosure::AbilityReplaced { pokemon, old, new } => {
                let seen = self.revealed_mut(pokemon, Part::Ability);
                if !seen.ability_changed {
                    seen.own_ability = Some(old);
                }
                seen.ability = Some(new);
                seen.ability_changed = true;
                seen.copied_from = None;
            }
            Disclosure::ItemShown(pokemon, item) => {
                self.revealed_mut(pokemon, Part::Item).item = Some(Some(item));
            }
            // The item last seen lost, at work after (a berry's heal once eaten, a Red Card's
            // drag once used up — a Symbiosis may have handed over another in between), shows
            // nothing new.
            Disclosure::ItemActed(pokemon, item) => {
                let seen = self.revealed_mut(pokemon, Part::Item);
                if seen.lost != Some(item) {
                    seen.item = Some(Some(item));
                }
            }
            Disclosure::ItemLost(pokemon, item) => {
                let seen = self.revealed_mut(pokemon, Part::Item);
                seen.item = Some(None);
                seen.lost = Some(item);
            }
            Disclosure::MoveUsed(pokemon, move_id) => {
                // Focus Punch's focus is seen gone as the move is used (the client's `useMove`);
                // another action leaves it to the turn's end (R-M10-43).
                if move_id == MoveId::FOCUS_PUNCH {
                    self.volatiles
                        .retain(|seen| *seen != (pokemon, VolatileConditionKind::FocusPunch));
                }
                self.note_move(pokemon, move_id, 1)
            }
            Disclosure::MoveShown(pokemon, move_id) => self.note_move(pokemon, move_id, 0),
            Disclosure::Transformed {
                pokemon,
                into,
                copied,
            } => {
                // Its ability is `into`'s (`setAbility(pokemon.ability, …, isTransform)`, no
                // line; Gen 1-2's none): as known of `into`, and to `into`'s side whatever it is
                // (R-M10-40).
                let theirs = self.revealed(into).ability;
                let seen = self.revealed_mut(pokemon, Part::Ability);
                seen.ability = theirs;
                seen.ability_changed = true;
                seen.copied_from = Some(into);
                // Gen 1 transforms into a transformed Pokémon: the moves are the ones that one took.
                let into = self.transformed_into(into).unwrap_or(into);
                self.moves.retain(|known| {
                    !(known.user == pokemon && known.kind == MoveKind::Transformed)
                });
                self.transforms.retain(|(on, _)| *on != pokemon);
                self.transforms.push((pokemon, into));
                for move_id in copied.into_iter().flatten() {
                    if !self.copied.contains(&(pokemon, into, move_id)) {
                        self.copied.push((pokemon, into, move_id));
                    }
                }
            }
            // Sketch becomes the move for good; Mimic's stands in its place for the stay.
            Disclosure::MoveCopied {
                pokemon,
                move_id,
                by: MoveId::SKETCH,
            } => match self.moves.iter_mut().find(|known| {
                known.user == pokemon
                    && known.kind == MoveKind::Own
                    && known.move_id == MoveId::SKETCH
            }) {
                Some(known) => {
                    known.move_id = move_id;
                    known.uses = 0;
                    self.merge_moves();
                }
                None => self.bump(pokemon, move_id, MoveKind::Own, 0),
            },
            Disclosure::MoveCopied {
                pokemon, move_id, ..
            } => {
                self.moves
                    .retain(|known| !(known.user == pokemon && known.kind == MoveKind::Mimicked));
                self.bump(pokemon, move_id, MoveKind::Mimicked, 0);
            }
            Disclosure::VolatileStarted(pokemon, kind) => {
                if !visibility.unseen.contains(kind) && !self.volatiles.contains(&(pokemon, kind)) {
                    self.volatiles.push((pokemon, kind));
                }
            }
            Disclosure::VolatileEnded(pokemon, kind) => {
                if !visibility.ending_unseen.contains(kind) {
                    self.volatiles.retain(|seen| *seen != (pokemon, kind));
                }
            }
            Disclosure::Acted(pokemon) => self
                .volatiles
                .retain(|(on, kind)| *on != pokemon || !visibility.until_it_acts.contains(*kind)),
            // On the field, the HP is the state's; off it, the sighting's — under the Pokémon
            // itself, as the event names one that has left (the render's `shown_id`).
            Disclosure::HpShown(pokemon, hp) => {
                if !self.is_on_field(pokemon)
                    && let Some(seen) = self.sighting_mut(pokemon)
                {
                    seen.hp = hp;
                }
            }
            Disclosure::TurnEnded => self
                .volatiles
                .retain(|(_, kind)| !visibility.for_the_turn.contains(*kind)),
            Disclosure::VolatilesPassed { from, to, kinds } => {
                for index in 0..self.left_with.len() {
                    let (on, kind) = self.left_with[index];
                    if on == from && kinds.contains(kind) && !self.volatiles.contains(&(to, kind)) {
                        self.volatiles.push((to, kind));
                    }
                }
            }
        }
        // One record a move: `merge_moves` keeps it so wherever a record changes its key.
        debug_assert!(
            self.moves.iter().enumerate().all(|(index, known)| {
                self.moves[..index]
                    .iter()
                    .all(|earlier| earlier.key() != known.key())
            }),
            "{:?}",
            self.moves
        );
    }

    /// The team preview (DESIGN.md §47.0 item 14): kept for the views, and what an open team
    /// sheet showed of each member its side brought known of that Pokémon from the start — its
    /// item, its ability (its own), all its moves, none of them seen used.
    pub fn show_team_preview(&mut self, preview: TeamPreview) {
        for member in preview.sides.iter().flatten() {
            let (Some(pokemon), Some(moves)) = (member.pokemon, &member.shown.moves) else {
                continue;
            };
            let seen = self.own_record(pokemon);
            if let Some(ability) = member.shown.ability {
                seen.ability = Some(ability);
                seen.own_ability = Some(ability);
            }
            if let Some(item) = member.shown.item {
                seen.item = Some(item);
            }
            for move_id in moves {
                self.bump(pokemon, *move_id, MoveKind::Own, 0);
            }
            if !self.sheets.contains(&pokemon) {
                self.sheets.push(pokemon);
            }
        }
        self.preview = Some(Arc::new(preview));
    }

    /// What the team preview showed, if there was one.
    pub fn team_preview(&self) -> Option<&TeamPreview> {
        self.preview.as_deref()
    }

    /// Whether an open team sheet showed all of `pokemon`'s moves.
    pub fn sheet_shown(&self, pokemon: PokemonId) -> bool {
        self.sheets.contains(&pokemon)
    }
}
