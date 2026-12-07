//! An egg move's father (`findEggMoveFathers`, `fatherCanLearn`) and the dex Gen 1's eggs come
//! from.

use crate::data;
use crate::format::legality::SpeciesFacts;
use crate::format::sources::{EggLimit, Sources, Tri};
use crate::format::validate::TeamValidator;

use super::js;

impl<'d> TeamValidator<'d> {
    /// The dex Gen 1's eggs come from (`dex.mod('gen2')`), else the format's: its species and its
    /// learnsets.
    fn egg_dex(
        &self,
    ) -> (
        &'d crate::format::legality::LegalityData,
        crate::format::learnset::Learnsets<'d>,
    ) {
        let learnsets = self
            .learnsets
            .expect("the father search reads the learnsets");
        if self.generation == 1
            && let (Some(gen2), Ok(gen2_learnsets)) =
                (self.legality_of(2), self.library.learnsets("gen2"))
        {
            return (gen2, gen2_learnsets);
        }
        (self.legality, learnsets)
    }

    /// Showdown `findEggMoveFathers(source, species, setSources, false, blacklist, noRecurse)`:
    /// whether a father can pass the egg moves the source needs.
    pub fn find_egg_move_fathers(
        &self,
        source: &str,
        species: &SpeciesFacts,
        set_sources: &Sources,
        blacklist: &mut Vec<String>,
        no_recurse: bool,
    ) -> bool {
        if !blacklist.contains(&species.id) {
            blacklist.push(species.id.clone());
        }
        // A tradeback's egg is a Gen 2 egg. `Math.max(NaN, 2)` is NaN (Rust's `max` would drop
        // the NaN).
        let parsed = js::source_gen_f64(source);
        let egg_gen = if parsed.is_nan() {
            f64::NAN
        } else {
            parsed.max(2.0)
        };
        if egg_gen >= 6.0 && set_sources.level_up_egg_moves.is_none() && species.mother.is_none() {
            return true;
        }
        // `limitedEggMoves`, without Pomeg's in Gen 3 (`null?.filter` is undefined).
        let mut egg_moves: Option<Vec<String>> = match &set_sources.limited_egg_moves {
            Tri::Some(moves) if egg_gen == 3.0 => Some(
                moves
                    .iter()
                    .filter(|m| {
                        !set_sources
                            .pomeg_egg_moves
                            .as_ref()
                            .is_some_and(|pomeg| pomeg.contains(m))
                    })
                    .cloned()
                    .collect(),
            ),
            Tri::Some(moves) => Some(moves.clone()),
            _ => None,
        };
        let Some(moves) = &egg_moves else {
            return true;
        };
        if moves.len() <= 1 && set_sources.level_up_egg_moves.is_none() {
            return true;
        }
        if let Some(level_up) = &set_sources.level_up_egg_moves
            && egg_gen >= 6.0
        {
            egg_moves = Some(level_up.clone());
        }
        let egg_moves = egg_moves.unwrap();
        let (dex, dex_learnsets) = self.egg_dex();
        let species_in = |name: &str| -> Option<SpeciesFacts> {
            dex.species_named(self.aliases, name).found().cloned()
        };
        let mut egg_groups = species.egg_groups.clone();
        if species.id == "nidoqueen" || species.id == "nidorina" {
            egg_groups = species_in("nidoranf")
                .map(|s| s.egg_groups)
                .unwrap_or_default();
        } else if species.id == "shedinja" {
            egg_groups = species_in("nincada")
                .map(|s| s.egg_groups)
                .unwrap_or_default();
        } else if self.generation == 1 {
            egg_groups = species_in(&species.id)
                .map(|s| s.egg_groups)
                .unwrap_or_default();
        }
        if egg_groups.first().map(String::as_str) == Some("Undiscovered") {
            egg_groups = species
                .evos
                .first()
                .and_then(|evo| species_in(evo))
                .map(|s| s.egg_groups)
                .unwrap_or_default();
        }
        if egg_groups.is_empty() || egg_groups[0] == "Undiscovered" {
            // Showdown throws: a species with no egg groups for the source.
            return false;
        }
        let smeargle_standard = self.species("Smeargle").nonstandard.is_none();
        if egg_groups.iter().any(|g| g == "Field") && smeargle_standard {
            return true;
        }
        for father_id in &dex.species_order {
            let Some(father) = dex.species(father_id) else {
                continue;
            };
            if father.nonstandard.is_some() || f64::from(father.generation) > egg_gen {
                continue;
            }
            if matches!(father.gender.as_deref(), Some("N" | "F")) {
                continue;
            }
            if dex_learnsets.data(&father.id).learnset.is_none() {
                continue;
            }
            if blacklist.contains(&father.id)
                && !["dragonite", "snorlax"].contains(&father.id.as_str())
            {
                continue;
            }
            // Not an NFE father: its evolution knows its moves and more (Combee, Salandit
            // excepted, their evolutions being female).
            if let Some(evolved) = father.evos.first().and_then(|evo| species_in(evo))
                && f64::from(evolved.generation) <= egg_gen
                && evolved.gender.as_deref() != Some("F")
            {
                continue;
            }
            if !father.egg_groups.iter().any(|g| egg_groups.contains(g)) {
                continue;
            }
            if !self.father_can_learn(species, father, &egg_moves, egg_gen, blacklist, no_recurse) {
                continue;
            }
            return true;
        }
        false
    }

    /// Showdown `fatherCanLearn(baseSpecies, species, moves, eggGen, blacklist, noRecurse)`: the
    /// father can know every egg move, with at most one from a restrictive source — a chain
    /// bred at most once more.
    fn father_can_learn(
        &self,
        base_species: &SpeciesFacts,
        father: &SpeciesFacts,
        moves: &[String],
        egg_gen: f64,
        blacklist: &mut Vec<String>,
        no_recurse: bool,
    ) -> bool {
        if self.learnset_data(&father.id).learnset.is_none() {
            return false;
        }
        if father.id == "smeargle" {
            return true;
        }
        let can_breed_with_smeargle = father.egg_groups.iter().any(|g| g == "Field")
            && self.species("Smeargle").nonstandard.is_none();
        let mut all_egg_sources = Sources {
            sources_before: if egg_gen.is_nan() { 0 } else { egg_gen as u32 },
            ..Sources::default()
        };
        let egg_gen_u = all_egg_sources.sources_before;
        for egg_move in moves {
            let mut egg_sources = Sources::default();
            for (current, learnset) in self.full_learnset(&father.id) {
                let egg_pokemon = if current.prevo.is_some() {
                    current.id.clone()
                } else {
                    String::new()
                };
                if let Some(sources) = learnset.get(egg_move) {
                    for move_source in sources {
                        let source_gen = js::source_gen_f64(move_source);
                        if egg_gen > 8.0 && source_gen <= 8.0 {
                            continue;
                        }
                        if source_gen > egg_gen {
                            continue;
                        }
                        let kind = js::char_at(move_source, 1);
                        let from_smeargle = kind == 'E' && can_breed_with_smeargle;
                        if !"ESDV".contains(kind) || from_smeargle {
                            egg_sources.add_gen(source_gen as u32);
                            break;
                        }
                        if kind == 'E' {
                            egg_sources.add(
                                &format!("{move_source}{egg_pokemon}"),
                                EggLimit::Limited(egg_move.clone()),
                            );
                            let move_gen = self
                                .legality
                                .move_named(self.aliases, egg_move)
                                .found()
                                .map_or(0, |m| m.generation);
                            if egg_gen == 2.0 && move_gen == 1 {
                                egg_sources.add(
                                    &format!("1ET{egg_pokemon}"),
                                    EggLimit::Limited(egg_move.clone()),
                                );
                            }
                        } else {
                            egg_sources.add(&format!("{move_source}{egg_pokemon}"), EggLimit::None);
                        }
                    }
                }
                if egg_sources.sources_before == egg_gen_u && egg_gen_u != 0 {
                    break;
                }
            }
            if egg_sources.sources_before == egg_gen_u && egg_gen_u != 0 {
                continue;
            }
            if egg_sources.sources_before == 0 && egg_sources.sources.is_empty() {
                return false;
            }
            let has_egg = egg_sources.sources.iter().any(|s| js::char_at(s, 1) == 'E');
            if egg_gen >= 3.0
                && has_egg
                && egg_sources.limited_egg_moves.is_null()
                && egg_sources.sources_before != 0
            {
                egg_sources.possibly_limited_egg_moves = Some(vec![data::to_id(&format!(
                    "{}{egg_move}",
                    egg_sources.sources_before
                ))]);
            }
            all_egg_sources.intersect_with(&mut egg_sources);
            if all_egg_sources.size() == 0 {
                return false;
            }
        }
        blacklist.push(father.id.clone());
        if let Tri::Some(limited) = &all_egg_sources.limited_egg_moves
            && limited.len() > 1
        {
            if no_recurse {
                return false;
            }
            let can_chainbreed = father
                .egg_groups
                .iter()
                .any(|g| !base_species.egg_groups.contains(g));
            if !can_chainbreed && limited.len() == moves.len() {
                return false;
            }
            let set_sources = Sources {
                limited_egg_moves: Tri::Some(limited.clone()),
                ..Sources::default()
            };
            let first = all_egg_sources.sources.first().cloned().unwrap_or_default();
            return self.find_egg_move_fathers(&first, father, &set_sources, blacklist, true);
        }
        true
    }
}
