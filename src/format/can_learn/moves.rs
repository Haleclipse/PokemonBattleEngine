//! Showdown's `validateMoves`: the set's moves against the species' learnsets.

use crate::data;
use crate::format::legality::{Named, SpeciesFacts};
use crate::format::set::TeamSet;
use crate::format::sources::Sources;
use crate::format::validate::{Problem, ProblemKind, TeamValidator};

use super::js;

impl<'d> TeamValidator<'d> {
    /// Showdown `validateMoves(species, moves, setSources, set, name)`.
    pub fn validate_moves(
        &self,
        species: &SpeciesFacts,
        moves: &[String],
        set_sources: &mut Sources,
        set: &TeamSet,
        name: &str,
    ) -> Vec<Problem> {
        let mut problems = Vec::new();
        let problem = |message: String| Problem::new(ProblemKind::Learnset, message);
        for (index, move_name) in moves.iter().enumerate() {
            let the_move = match self.legality.move_named(self.aliases, move_name) {
                Named::Found(the_move) => the_move,
                // (`validateSet` has refused a move that does not exist already.)
                _ => continue,
            };
            if let Some(found) = self.check_can_learn(the_move, species, set_sources, set) {
                problems.push(
                    problem(format!("{name}{found}"))
                        .at(crate::format::validate::SetField::Move(index)),
                );
                break;
            }
        }
        if set_sources.size() != 0 && set_sources.move_evo_carry_count > 3 {
            if set_sources.sources_before < 6 {
                set_sources.sources_before = 0;
            }
            set_sources.sources.retain(|s| {
                js::char_at(s, 1) == 'E' && js::char_at(s, 0).to_digit(10).unwrap_or(0) >= 6
            });
            if set_sources.size() == 0 {
                problems.push(problem(format!(
                    "{name} needs to know {} to evolve, so it can only know 3 other moves from {}.",
                    species.evo_move.as_deref().unwrap_or("a Fairy-type move"),
                    species.prevo.as_deref().unwrap_or("undefined")
                )));
            }
        }
        if !problems.is_empty() {
            return problems;
        }
        if set_sources.is_hidden == Some(true) {
            set_sources
                .sources
                .retain(|s| js::char_at(s, 0).to_digit(10).unwrap_or(0) >= 5);
            if set_sources.sources_before < 5 {
                set_sources.sources_before = 0;
            }
            let can_use_ability_patch = self.generation >= 8 && self.mod_name != "gen8dlc1";
            if set_sources.size() == 0
                && !can_use_ability_patch
                && self.table.has("obtainableabilities")
            {
                problems.push(problem(format!(
                    "{name} has a hidden ability - it can't have moves only learned before gen 5."
                )));
                return problems;
            }
        }
        if let Some(baby_id) = set_sources.baby_only.clone()
            && !set_sources.sources.is_empty()
        {
            let baby = self.species(&baby_id);
            let baby_evo = baby
                .evos
                .first()
                .map(|e| data::to_id(e))
                .unwrap_or_default();
            set_sources
                .sources
                .retain(|source| match js::char_at(source, 1) {
                    'S' => {
                        let id = source.split(' ').nth(1).unwrap_or_default();
                        id == baby.id
                    }
                    'E' | 'D' => baby_evo.is_empty() || source[2..] != baby_evo,
                    _ => true,
                });
            if set_sources.size() == 0 {
                problems.push(problem(format!(
                    "{name}'s event/egg moves are from an evolution, and are incompatible with its \
                     moves from {}.",
                    baby.name
                )));
            }
        }
        if let Some(baby_id) = set_sources.baby_only.clone()
            && set_sources.size() != 0
            && self.generation > 2
        {
            let baby = self.species(&baby_id);
            let baby_gen = u32::from(baby.generation);
            set_sources.sources.retain(|source| {
                // `baby.gen > parseInt(…)`: false for NaN, the source kept.
                if js::char_at(source, 0)
                    .to_digit(10)
                    .is_some_and(|g| baby_gen > g)
                    && !source.starts_with("1ST")
                {
                    return false;
                }
                !(baby_gen > 2 && source == "7V")
            });
            if set_sources.sources_before < baby_gen {
                set_sources.sources_before = 0;
            }
            if set_sources.size() == 0 {
                problems.push(problem(format!(
                    "{name} has moves from before Gen {baby_gen}, which are incompatible with its \
                     moves from {}.",
                    baby.name
                )));
            }
        }
        problems
    }
}
