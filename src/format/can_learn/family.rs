//! The learnset's family: a species' learnset data, its parent (`learnsetParent`), the full
//! learnset (`getFullLearnset`), the egg-moves-only species and what a mother can pass on.

use std::borrow::Cow;

use crate::data;
use crate::format::learnset::{Learnset, MoveSources};
use crate::format::legality::SpeciesFacts;
use crate::format::validate::TeamValidator;

impl<'d> TeamValidator<'d> {
    pub(super) fn learnset_data(&self, id: &str) -> &'d Learnset {
        self.learnset_data_or_none(id)
    }

    /// Showdown `getLearnsetData(id)`: no data at all on the learnset seam's empty side.
    pub(in crate::format) fn learnset_data_or_none(&self, id: &str) -> &'d Learnset {
        match &self.learnsets {
            Some(learnsets) => learnsets.data(id),
            None => crate::format::learnset::Learnset::none(),
        }
    }

    /// Showdown `learnsetParent(species, checkingMoves)`.
    pub fn learnset_parent(
        &self,
        species: &SpeciesFacts,
        checking_moves: bool,
    ) -> Option<Cow<'d, SpeciesFacts>> {
        if ["Gastrodon", "Pumpkaboo", "Sinistea", "Tatsugiri"]
            .contains(&species.base_species.as_str())
            && species.forme.is_some()
        {
            return Some(self.species(&species.base_species));
        }
        if let Some(prevo) = &species.prevo {
            let prevo = self.species(prevo);
            if u32::from(prevo.generation) > self.generation.max(2) {
                return None;
            }
            return Some(prevo);
        }
        if let Some(changes_from) = &species.changes_from
            && species.base_species != "Kyurem"
        {
            return Some(self.species(changes_from));
        }
        if checking_moves && !species.base_species.is_empty() {
            let mut base = self.species(&species.base_species);
            if base.prevo.is_some() {
                while let Some(prevo) = base.prevo.clone() {
                    base = self.species(&prevo);
                }
                return Some(base);
            }
        }
        None
    }

    /// Showdown `getFullLearnset(id)`: the species' learnset and its family's, nearest first.
    pub fn full_learnset(&self, id: &str) -> Vec<(Cow<'d, SpeciesFacts>, &'d MoveSources)> {
        let mut out = Vec::new();
        let mut species = Some(self.species(id));
        let mut checked: Vec<String> = Vec::new();
        while let Some(current) = species.take() {
            if current.name.is_empty() || checked.contains(&current.id) {
                break;
            }
            checked.push(current.id.clone());
            let data = self.learnset_data(&current.id);
            if let Some(learnset) = &data.learnset {
                species = self.learnset_parent(&current, true);
                out.push((current, learnset));
                continue;
            }
            let own = current
                .changes_from
                .clone()
                .unwrap_or_else(|| current.base_species.clone());
            if own != current.name {
                // A forme without its own learnset.
                species = Some(self.species(&own));
                continue;
            }
            if current.nonstandard.is_some() {
                return out;
            }
            if let Some(prevo) = &current.prevo
                && self.learnset_data(&data::to_id(prevo)).learnset.is_some()
            {
                species = Some(self.species(&data::to_id(prevo)));
                continue;
            }
            // Showdown throws here: a species with no learnset data at all.
            break;
        }
        out
    }

    /// Showdown `eggMovesOnly(child, father)`: a forme that inherits only egg moves.
    pub fn egg_moves_only(&self, child: &SpeciesFacts, father: &SpeciesFacts) -> bool {
        if child.base_species == father.base_species {
            return false;
        }
        let mut father = Some(Cow::Borrowed(father));
        while let Some(current) = father {
            if current.name == child.name {
                return false;
            }
            father = self.learnset_parent(&current, false);
        }
        true
    }

    /// Showdown `motherCanLearn(species, move)`.
    pub(super) fn mother_can_learn(&self, species: &str, move_id: &str) -> bool {
        !species.is_empty()
            && self
                .full_learnset(species)
                .iter()
                .any(|(_, learnset)| learnset.contains_key(move_id))
    }
}
