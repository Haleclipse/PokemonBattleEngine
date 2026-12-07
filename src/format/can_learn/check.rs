//! Showdown's `checkCanLearn`: the union of every way a species (and its prevolutions) learns a
//! move, intersected with the set's sources.

use std::borrow::Cow;

use crate::data;
use crate::format::legality::{SpeciesFacts, ThingFacts};
use crate::format::set::TeamSet;
use crate::format::sources::{EggLimit, Sources, Tri};
use crate::format::validate::TeamValidator;

use super::js;

/// The HM moves a transfer out of Gen 3 loses, and out of Gen 4.
const GEN3_HMS: [&str; 8] = [
    "cut",
    "fly",
    "surf",
    "strength",
    "flash",
    "rocksmash",
    "waterfall",
    "dive",
];

const GEN4_HMS: [&str; 7] = [
    "cut",
    "fly",
    "surf",
    "strength",
    "rocksmash",
    "waterfall",
    "rockclimb",
];

impl<'d> TeamValidator<'d> {
    /// Showdown `checkCanLearn(move, species, setSources, set)`: `None` if the set can have the
    /// move (its sources narrowed), else the problem's rest (`'s move Tackle can't be …`).
    pub fn check_can_learn(
        &self,
        the_move: &ThingFacts,
        original: &SpeciesFacts,
        set_sources: &mut Sources,
        set: &TeamSet,
    ) -> Option<String> {
        let table = &self.table;
        let generation = self.generation;
        let move_id = the_move.id.as_str();
        let base_species = original;
        let level = if set.level == 0 { 100 } else { set.level };
        let mut can_learn_species: Vec<String> = Vec::new();
        let mut cant_learn_reason: Option<String> = None;
        let mut limit1 = true;
        let mut sketch = false;
        let mut blocked_hm = false;
        let mut baby_only = String::new();
        let mut min_learn_gen = generation;
        let mut move_sources = Sources::default();
        let no_future_gen = !table.has("allowtradeback");
        let can_sketch_post_gen7 = table.has("sketchpostgen7moves") || self.mod_name == "gen8bdsp";
        let mut tradeback_eligible = false;
        let full = self.full_learnset(&original.id);
        if full.is_empty() {
            return Some(" can't learn any moves at all.".into());
        }
        let only_legal_abilities = table.has("obtainableabilities");
        let can_use_ability_patch = generation >= 8 && self.mod_name != "gen8dlc1";
        let ability = self.ability(&set.ability);
        for (species, learnset) in &full {
            if generation <= 2 && species.generation == 1 {
                tradeback_eligible = true;
            }
            let checking_prevo = species.base_species != original.base_species;
            if checking_prevo
                && move_sources.size() == 0
                && (set_sources.baby_only.is_none() || species.prevo.is_none())
            {
                baby_only = species.id.clone();
            }
            let forme_cant_inherit = self.egg_moves_only(species, base_species);
            if forme_cant_inherit && generation < 9 {
                break;
            }
            let mut sources: Vec<String> = learnset.get(move_id).cloned().unwrap_or_default();
            if move_id == "sketch" {
                sketch = true;
            } else if let Some(sketch_sources) = learnset.get("sketch") {
                if the_move.nosketch || the_move.z || the_move.max.is_some() {
                    cant_learn_reason = Some("can't be Sketched.".into());
                } else if the_move.generation > 7
                    && !can_sketch_post_gen7
                    && (generation == 8
                        || (generation == 9 && ["gen9dlc1", "gen9predlc"].contains(&self.mod_name)))
                {
                    cant_learn_reason = Some(format!(
                        "can't be Sketched because it's a Gen {0} move and Sketch isn't \
                         available in Gen {0}.",
                        the_move.generation
                    ));
                } else {
                    if sources.is_empty() || move_sources.size() == 0 {
                        sketch = true;
                    }
                    let mut all = sketch_sources.clone();
                    all.extend(sources);
                    sources = all;
                }
            }
            let mut can_use_home_relearner = false;
            for learned_source in sources {
                let mut learned = learned_source;
                let learned_gen = js::char_at(&learned, 0).to_digit(10).unwrap_or(0);
                let kind = js::char_at(&learned, 1);
                if forme_cant_inherit && (kind != 'E' || learned_gen < 9) {
                    continue;
                }
                if let Some(domain) = &set_sources.learnset_domain
                    && !domain.contains(&format!(
                        "{learned_gen}{}",
                        data::to_id(&species.base_species)
                    ))
                    && (kind != 'E' || learned_gen < 8)
                {
                    if cant_learn_reason.is_none() {
                        let restrictive = set_sources.restrictive_moves.clone().unwrap_or_default();
                        cant_learn_reason =
                            Some(format!("is incompatible with {}.", restrictive.join(", ")));
                    }
                    continue;
                }
                let min_source_gen = table.numbers.min_source_gen;
                if learned_gen < min_source_gen && !can_use_home_relearner {
                    if cant_learn_reason.is_none() {
                        cant_learn_reason = Some(format!(
                            "can't be transferred from Gen {learned_gen} to {min_source_gen}."
                        ));
                    }
                    continue;
                }
                if no_future_gen && learned_gen > generation {
                    if cant_learn_reason.is_none() {
                        cant_learn_reason = Some(format!(
                            "can't be transferred from Gen {learned_gen} to {generation}."
                        ));
                    }
                    continue;
                }
                if learned_gen == 9 && kind != 'S' {
                    can_use_home_relearner = true;
                }
                if base_species.evo_region.as_deref() == Some("Alola")
                    && checking_prevo
                    && learned_gen >= 8
                    && (generation < 9 || kind != 'E')
                {
                    cant_learn_reason = Some(format!(
                        "is from a {} that can't be transferred to USUM to evolve into {}.",
                        species.name, base_species.name
                    ));
                    continue;
                }
                if learned_gen < 7
                    && set_sources.is_hidden == Some(true)
                    && !can_use_ability_patch
                    && only_legal_abilities
                    && !self.hidden_ability_in(learned_gen, &base_species.name)
                {
                    cant_learn_reason =
                        Some("can only be learned in gens without Hidden Abilities.".into());
                    continue;
                }
                if generation < 6
                    && u32::from(ability.generation) > learned_gen
                    && !checking_prevo
                    && only_legal_abilities
                {
                    cant_learn_reason = Some(format!(
                        "is learned in gen {learned_gen}, but the Ability {} did not exist then.",
                        ability.name
                    ));
                    continue;
                }
                if species.nonstandard.as_deref() != Some("CAP") {
                    if generation >= 4 && learned_gen <= 3 && GEN3_HMS.contains(&move_id) {
                        cant_learn_reason = Some(
                            "can't be transferred from Gen 3 to 4 because it's an HM move.".into(),
                        );
                        continue;
                    }
                    if generation >= 5 && learned_gen <= 4 && GEN4_HMS.contains(&move_id) {
                        cant_learn_reason = Some(
                            "can't be transferred from Gen 4 to 5 because it's an HM move.".into(),
                        );
                        continue;
                    }
                    if generation >= 5
                        && ["defog", "whirlpool"].contains(&move_id)
                        && learned_gen <= 4
                    {
                        blocked_hm = true;
                    }
                }
                if kind == 'L' {
                    let learned_level = js::leading_number(&learned[2..]);
                    if level >= learned_level || learned_gen == 7 {
                        // Past the level (Gen 7 relearns any level-up move).
                    } else if table.has("pomegglitchclause")
                        && level >= 5
                        && learned_gen == 3
                        && species.can_hatch
                    {
                        learned = format!("{learned_gen}Epomeg");
                    } else if species.gender.as_deref() != Some("N")
                        && learned_gen >= 2
                        && species.can_hatch
                    {
                        // An egg move.
                        if species.gender.as_deref() == Some("M")
                            && !self.mother_can_learn(
                                &data::to_id(species.mother.as_deref().unwrap_or_default()),
                                move_id,
                            )
                        {
                            cant_learn_reason =
                                Some(format!("is learned at level {learned_level}."));
                            continue;
                        }
                        learned = format!("{learned_gen}Eany");
                    } else {
                        cant_learn_reason = Some(format!("is learned at level {learned_level}."));
                        continue;
                    }
                }
                let kind = js::char_at(&learned, 1);
                let tail = &learned[1..];
                if (learned_gen >= 8 && kind == 'E' && tail != "Eany" && tail != "Epomeg")
                    || "LMTR".contains(kind)
                {
                    if learned_gen == generation && kind != 'R' {
                        // A level-up, TM or tutor move of this generation: always available.
                        if !(learned_gen >= 8 && kind == 'E')
                            && !baby_only.is_empty()
                            && species.evo_level.is_some()
                        {
                            set_sources.add_go_incompatible_move(&the_move.name);
                        }
                        if move_sources.move_evo_carry_count == 0 && baby_only.is_empty() {
                            return None;
                        }
                    }
                    if kind == 'R' {
                        move_sources.restricted_move = Some(move_id.to_string());
                    }
                    limit1 = false;
                    move_sources.add_gen(learned_gen);
                } else if kind == 'E' {
                    let mut limit = EggLimit::None;
                    if tail == "Eany" {
                        if species.gender.as_deref() == Some("F") {
                            limit = EggLimit::Limited(the_move.id.clone());
                            move_sources.level_up_egg_moves = Some(vec![the_move.id.clone()]);
                        } else {
                            limit = EggLimit::Unlimited;
                        }
                    } else if tail == "Epomeg" {
                        move_sources.pomeg_egg_moves = Some(vec![the_move.id.clone()]);
                    } else if learned_gen < 6
                        || species.mother.as_deref().is_some_and(|mother| {
                            !self.mother_can_learn(&data::to_id(mother), move_id)
                        })
                    {
                        limit = EggLimit::Limited(the_move.id.clone());
                    }
                    learned = format!(
                        "{learned_gen}E{}",
                        if species.prevo.is_some() {
                            species.id.as_str()
                        } else {
                            ""
                        }
                    );
                    if tradeback_eligible && learned_gen == 2 && the_move.generation <= 1 {
                        move_sources.add(&format!("1ET{}", &learned[2..]), limit.clone());
                    }
                    move_sources.add(&learned, limit);
                } else if kind == 'S' {
                    if tradeback_eligible && learned_gen == 2 && the_move.generation <= 1 {
                        move_sources.add(
                            &format!("1ST{} {}", &learned[2..], species.id),
                            EggLimit::None,
                        );
                    }
                    move_sources.add(&format!("{learned} {}", species.id), EggLimit::None);
                    // `eventData[parseInt(learned.charAt(2))]`: the index's first digit.
                    let index = js::char_at(&learned, 2).to_digit(10).unwrap_or(0) as usize;
                    let emerald = self
                        .learnset_data(&species.id)
                        .event_data
                        .as_ref()
                        .and_then(|events| events.get(index))
                        .is_some_and(|event| event.emerald_event_egg);
                    if emerald && learned_gen == 3 {
                        move_sources.pomeg_event_egg =
                            Tri::Some(format!("{learned} {}", species.id));
                    }
                } else if kind == 'D' {
                    move_sources.add(&format!("{learned}{}", species.id), EggLimit::None);
                    if move_sources.sources_before == 0 {
                        move_sources.dream_world_move_count += 1;
                    }
                } else if kind == 'V' && table.numbers.min_source_gen < learned_gen {
                    if learned == "8V" && !baby_only.is_empty() && species.evo_level.is_some() {
                        set_sources.add_go_incompatible_move(&the_move.name);
                    }
                    move_sources.add(&learned, EggLimit::None);
                }
                let base_id = data::to_id(&base_species.base_species);
                if kind == 'E' && learned_gen >= 8 && !can_learn_species.contains(&base_id) {
                    can_learn_species.push(base_id);
                }
                let own_id = data::to_id(&species.base_species);
                if !can_learn_species.contains(&own_id) {
                    can_learn_species.push(own_id);
                }
                min_learn_gen = min_learn_gen.min(learned_gen);
            }
            if can_use_home_relearner {
                let learnsets = self.learnsets.as_ref().unwrap();
                let mut full_sources: Vec<String> = Vec::new();
                if !["nincada", "spinda"].contains(&species.id.as_str())
                    && let Some(bdsp) = learnsets.external(&species.id, false, &the_move.id)
                {
                    full_sources.extend(bdsp.iter().cloned());
                }
                if let Some(legends) = learnsets.external(&species.id, true, &the_move.id) {
                    full_sources.extend(legends.iter().cloned());
                }
                for source in full_sources {
                    // Brilliant Diamond / Shining Pearl's and Legends' non-event sources reach
                    // Gen 9 through HOME's relearner, the level permitting.
                    if js::char_at(&source, 1) == 'S' {
                        continue;
                    }
                    if js::char_at(&source, 1) == 'L' && level < js::leading_number(&source[2..]) {
                        continue;
                    }
                    return None;
                }
            }
            if table.has("mimicglitchclause") && species.generation < 5 {
                let glitch = ["metronome", "copycat", "transform", "mimic", "assist"]
                    .iter()
                    .any(|glitch| {
                        learnset.contains_key(*glitch)
                            && !(*glitch == "mimic"
                                && ability.generation == 4
                                && species.prevo.is_none())
                    });
                if glitch {
                    move_sources.add_gen(4);
                    if the_move.generation < 5 {
                        limit1 = false;
                    }
                }
            }
            if move_sources.size() == 0
                && ((species.evo_type.as_deref() == Some("levelMove")
                    && species.evo_move.as_deref() != Some(the_move.name.as_str()))
                    || (species.id == "sylveon" && the_move.move_type.as_deref() != Some("Fairy")))
            {
                move_sources.move_evo_carry_count = 1;
            }
        }
        if limit1 && sketch {
            if let Some(sketched) = &set_sources.sketch_move {
                return Some(format!(
                    " can't Sketch {} and {sketched} because it can only Sketch 1 move.",
                    the_move.name
                ));
            }
            set_sources.sketch_move = Some(the_move.name.clone());
        }
        if blocked_hm {
            if set_sources.hm.is_some() {
                return Some(
                    " can't simultaneously transfer Defog and Whirlpool from Gen 4 to 5.".into(),
                );
            }
            set_sources.hm = Some(move_id.to_string());
        }
        let restrictive = set_sources.restrictive_moves.get_or_insert_with(Vec::new);
        if !restrictive.contains(&the_move.name) {
            restrictive.push(the_move.name.clone());
        }
        // A Pokémon that cannot be sent from GO to Let's Go (a purified one, Mew) reaches Let's
        // Go's moves through HOME alone: a chain of four level-up moves, no TM.
        let checked = if baby_only.is_empty() {
            Some(Cow::Borrowed(base_species))
        } else {
            full.last().map(|(species, _)| species.clone())
        };
        if let Some(checked) = checked
            && (set_sources.pokemon_go_source.as_deref() == Some("purified") || checked.id == "mew")
            && let Some(restrictive) = self
                .pokemon_go
                .and_then(|go| go.get(&checked.id))
                .and_then(|go| go.lgpe_restrictive_moves.as_ref())
        {
            let mut level_up_count = 0;
            let known: Vec<String> = set_sources
                .restrictive_moves
                .iter()
                .flatten()
                .map(|m| data::to_id(m))
                .collect();
            for (restrictive_move, move_level) in &restrictive.0 {
                if *restrictive_move == the_move.id
                    && (*move_level == 0 || (set.level != 0 && (set.level as i32) < *move_level))
                {
                    set_sources.add_go_incompatible_move(&the_move.name);
                }
                if level_up_count != 0 {
                    level_up_count += 1;
                }
                if known.contains(restrictive_move) {
                    if level_up_count == 0 {
                        level_up_count += 1;
                    } else if level_up_count > 4 {
                        set_sources.add_go_incompatible_move("");
                    }
                }
            }
        }
        if !tradeback_eligible {
            let mut next = Cow::Borrowed(base_species);
            if self.learnset_data(&next.id).learnset.is_none() {
                let own = next
                    .changes_from
                    .clone()
                    .unwrap_or_else(|| next.base_species.clone());
                next = self.species(&own);
            }
            let mut species_count = 0;
            while !next.name.is_empty() {
                let base_id = data::to_id(&next.base_species);
                for g in u32::from(next.generation)..=generation {
                    if can_learn_species.contains(&base_id)
                        || (0 < species_count && species_count < can_learn_species.len())
                        || (species_count == 0 && g >= min_learn_gen)
                        || (species_count == can_learn_species.len()
                            && g <= move_sources.sources_before)
                    {
                        move_sources
                            .learnset_domain
                            .get_or_insert_with(Vec::new)
                            .push(format!("{g}{base_id}"));
                    }
                }
                // (Showdown compares the species' own id with the base species' ids here.)
                if can_learn_species.contains(&next.id) {
                    species_count += 1;
                }
                next = self.species(next.prevo.as_deref().unwrap_or_default());
            }
        }
        if move_sources.size() == 0 {
            return Some(match cant_learn_reason {
                Some(reason) => format!("'s move {} {reason}", the_move.name),
                None => format!(" can't learn {}.", the_move.name),
            });
        }
        let has_egg = move_sources
            .sources
            .iter()
            .any(|s| js::char_at(s, 1) == 'E');
        if generation >= 3
            && has_egg
            && move_sources.limited_egg_moves.is_null()
            && move_sources.sources_before != 0
        {
            move_sources.possibly_limited_egg_moves = Some(vec![data::to_id(&format!(
                "{}{}",
                move_sources.sources_before, the_move.id
            ))]);
        }
        let backup = (set_sources.sources.clone(), set_sources.sources_before);
        set_sources.intersect_with(&mut move_sources);
        if set_sources.size() == 0 {
            set_sources.sources = backup.0;
            set_sources.sources_before = backup.1;
            let restrictive = set_sources.restrictive_moves.clone().unwrap_or_default();
            return Some(format!(
                "'s moves {} are incompatible.",
                restrictive.join(", ")
            ));
        }
        if !baby_only.is_empty() {
            set_sources.baby_only = Some(baby_only);
        }
        None
    }

    /// Whether the species had its Hidden Ability in that generation
    /// (`dex.forGen(gen).species.get(name).abilities['H']`).
    pub(super) fn hidden_ability_in(&self, generation: u32, species: &str) -> bool {
        self.legality_of(generation)
            .and_then(|legality| {
                legality
                    .species_named(self.aliases, species)
                    .found()
                    .cloned()
            })
            .is_some_and(|species| species.abilities.contains_key("H"))
    }
}
