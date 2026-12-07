//! The events: `getEventOnlyData`, `validateSource` and `validateEvent`.

use std::borrow::Cow;

use crate::data;
use crate::format::learnset::{EventInfo, EventShiny};
use crate::format::legality::SpeciesFacts;
use crate::format::set::TeamSet;
use crate::format::sources::Sources;
use crate::format::validate::TeamValidator;

use super::js;

/// `Dex.stats.names`, by Showdown's stat id.
fn stat_name(stat: &str) -> &'static str {
    match stat {
        "hp" => "HP",
        "atk" => "Attack",
        "def" => "Defense",
        "spa" => "Special Attack",
        "spd" => "Special Defense",
        _ => "Speed",
    }
}

impl<'d> TeamValidator<'d> {
    /// Showdown `getEventOnlyData(species)`: the events of an event-only species (its own, its
    /// prevolution's, its base forme's).
    pub fn event_only_data(
        &self,
        species: &SpeciesFacts,
        no_recurse: bool,
    ) -> Option<(Cow<'d, SpeciesFacts>, &'d Vec<EventInfo>)> {
        let data = self.learnset_data(&species.id);
        if !data.event_only {
            if no_recurse {
                return None;
            }
            let prevo = self.species(species.prevo.as_deref().unwrap_or_default());
            return self.event_only_data(&prevo, true);
        }
        if data.event_data.is_none() && species.forme.is_some() {
            let base = self.species(&species.base_species);
            return self.event_only_data(&base, true);
        }
        data.event_data
            .as_ref()
            .map(|events| (self.species(&species.id), events))
    }

    /// Showdown `validateSource(set, source, setSources, species, because)`: `None` when the
    /// set can come from the source, else its problems (none listed without `because`).
    pub fn validate_source(
        &self,
        set: &mut TeamSet,
        source: &str,
        set_sources: &Sources,
        species: &SpeciesFacts,
        because: Option<&str>,
    ) -> Option<Vec<String>> {
        let kind = js::char_at(source, 1);
        let (event, event_species): (Cow<'_, EventInfo>, Cow<'_, SpeciesFacts>) = if kind == 'S' {
            let rest = &source[if js::char_at(source, 2) == 'T' { 3 } else { 2 }..];
            let mut parts = rest.split(' ');
            let index = js::leading_number(parts.next().unwrap_or_default()) as usize;
            let id = parts.next().unwrap_or_default();
            // Gen 1's events are Gen 2's.
            let event_species = if self.generation == 1 {
                self.legality_of(2)
                    .and_then(|gen2| gen2.species_named(self.aliases, id).found().cloned())
                    .map(Cow::Owned)
                    .unwrap_or_else(|| self.species(id))
            } else {
                self.species(id)
            };
            // Showdown throws on a source with no event behind it: not a source then.
            let Some(event) = self
                .learnset_data(&event_species.id)
                .event_data
                .as_ref()
                .and_then(|events| events.get(index))
            else {
                return Some(Vec::new());
            };
            (Cow::Borrowed(event), event_species)
        } else if source == "7V" {
            let is_mew = species.id == "mew";
            let is_celebi = species.id == "celebi";
            let g7_name = if species.generation > 2 && species.prevo.is_some() {
                species.prevo.clone().unwrap()
            } else {
                species.id.clone()
            };
            let event = EventInfo {
                generation: 2,
                level: Some(if is_mew {
                    5
                } else if is_celebi {
                    30
                } else {
                    3
                }),
                perfect_ivs: Some(if is_mew || is_celebi { 5 } else { 3 }),
                is_hidden: self.hidden_ability_in(7, &g7_name),
                shiny: if is_mew {
                    EventShiny::Never
                } else {
                    EventShiny::May
                },
                from: Some("Gen 1-2 Virtual Console transfer".into()),
                ..EventInfo::default()
            };
            (Cow::Owned(event), Cow::Borrowed(species))
        } else if source == "8V" {
            let is_mew = species.id == "mew";
            let event = EventInfo {
                generation: 8,
                perfect_ivs: is_mew.then_some(3),
                shiny: if is_mew {
                    EventShiny::Never
                } else {
                    EventShiny::May
                },
                from: Some("Gen 7 Let's Go! HOME transfer".into()),
                ..EventInfo::default()
            };
            (Cow::Owned(event), Cow::Borrowed(species))
        } else if kind == 'D' {
            let event = EventInfo {
                generation: 5,
                level: Some(10),
                from: Some("Gen 5 Dream World".into()),
                is_hidden: self.hidden_ability_in(5, &species.id),
                ..EventInfo::default()
            };
            (Cow::Owned(event), Cow::Borrowed(species))
        } else if kind == 'E' {
            // An egg: some father must pass its egg moves (`findEggMoveFathers`); without the
            // learnsets, the seam's empty side, one always does.
            if self.learnsets.is_none()
                || self.find_egg_move_fathers(source, species, set_sources, &mut Vec::new(), false)
            {
                return None;
            }
            return Some(Vec::new());
        } else {
            // Showdown throws on a source it cannot identify.
            return Some(Vec::new());
        };
        self.validate_event(
            set,
            set_sources,
            &event,
            &event_species,
            because,
            "from an event",
        )
    }

    /// Showdown `validateEvent(set, setSources, eventData, eventSpecies, because, from)`: `None`
    /// when the set matches the event (its gender then the event's), else its problems (none
    /// listed in the fast form, without `because`).
    pub fn validate_event(
        &self,
        set: &mut TeamSet,
        set_sources: &Sources,
        event: &EventInfo,
        event_species: &SpeciesFacts,
        because: Option<&str>,
        from: &str,
    ) -> Option<Vec<String>> {
        let table = &self.table;
        let generation = self.generation;
        let species = self.species(&set.species);
        let max_source_gen = if table.has("allowtradeback") {
            (generation + 1).clamp(1, 8)
        } else {
            generation
        };
        let mut name = set.species.clone();
        if !set.name.is_empty() && set.species != set.name && species.base_species != set.name {
            name = format!("{} ({})", set.name, set.species);
        }
        let fast = because.is_none();
        let because = because.unwrap_or_default();
        let from = match &event.from {
            Some(origin) => format!("from {origin}"),
            None => from.to_string(),
        };
        let etc = format!("{because} {from}");
        let mut problems: Vec<String> = Vec::new();
        macro_rules! fail {
            ($message:expr) => {{
                if fast {
                    return Some(Vec::new());
                }
                problems.push($message);
            }};
        }
        let min_source_gen = table.numbers.min_source_gen;
        if generation < 8 && min_source_gen > event.generation {
            fail!(format!(
                "This format requires Pokemon from gen {min_source_gen} or later and {name} is \
                 from gen {}{etc}.",
                event.generation
            ));
        }
        if max_source_gen < event.generation {
            fail!(format!(
                "This format is in gen {generation} and {name} is from gen {}{etc}.",
                event.generation
            ));
        }
        if event.japan && self.mod_name != "gen1jpn" {
            fail!(format!(
                "{name} has moves from Japan-only events, but this format simulates \
                 International Yellow/Crystal which can't trade with Japanese games."
            ));
        }
        if let Some(level) = event.level.filter(|l| *l != 0)
            && set.level < level
        {
            fail!(format!("{name} must be at least level {level}{etc}."));
        }
        if (generation == 3 || generation == 4)
            && event.level == Some(100)
            && let Some(evs) = &set.evs
        {
            for ev in [evs.hp, evs.atk, evs.def, evs.spa, evs.spd, evs.spe] {
                if ev > 100 {
                    problems.push(format!(
                        "{name} can't have more than 100 EVs in any stat, because it is only \
                         obtainable from level 100 events. Level 100 Pokemon can only gain EVs \
                         from vitamins (Carbos etc), which are capped at 100 EVs."
                    ));
                }
                if !(ev % 10 == 0 || (ev % 10 == 8 && ev % 4 == 0)) {
                    problems.push(format!(
                        "{name} can only have EVs that are multiples of 10, because it is only \
                         obtainable from level 100 events. Level 100 Pokemon can only gain EVs \
                         from vitamins (Carbos etc), which boost in multiples of 10."
                    ));
                }
            }
        }
        let event_shiny = event.shiny != EventShiny::Never;
        if (event.shiny == EventShiny::Must && !set.shiny) || (!event_shiny && set.shiny) {
            let required = if event_shiny {
                " be shiny"
            } else {
                " not be shiny"
            };
            fail!(format!("{name} must{required}{etc}."));
        }
        if let Some(gender) = &event.gender
            && !set.gender.is_empty()
            && *gender != set.gender
        {
            fail!(format!("{name}'s gender must be {gender}{etc}."));
        }
        let can_mint = generation > 7;
        if let Some(nature) = &event.nature
            && *nature != set.nature
            && !can_mint
        {
            fail!(format!(
                "{name} must have a {nature} nature{etc} - Mints are only available starting gen 8."
            ));
        }
        let mut required_ivs = 0;
        if let Some(ivs) = &event.ivs {
            let can_bottle_cap =
                generation >= 7 && set.level >= if generation < 9 { 100 } else { 50 };
            let set_ivs = *set.ivs.get_or_insert(crate::format::set::Stats::filled(31));
            for (stat, required) in &ivs.0 {
                let have = match stat.as_str() {
                    "hp" => set_ivs.hp,
                    "atk" => set_ivs.atk,
                    "def" => set_ivs.def,
                    "spa" => set_ivs.spa,
                    "spd" => set_ivs.spd,
                    _ => set_ivs.spe,
                };
                if can_bottle_cap && have == 31 {
                    continue;
                }
                if have != *required {
                    fail!(format!(
                        "{name} must have {required} {} IVs{etc}.",
                        stat_name(stat)
                    ));
                }
            }
            if can_bottle_cap && ivs.0.len() >= 6 {
                let stat = |name: &str| ivs.get(name).unwrap_or(0);
                let stats = crate::format::set::Stats {
                    hp: stat("hp"),
                    atk: stat("atk"),
                    def: stat("def"),
                    spa: stat("spa"),
                    spd: stat("spd"),
                    spe: stat("spe"),
                };
                let required_type = self.hidden_power_type(&stats);
                if !set.hp_type.is_empty() && set.hp_type != required_type {
                    fail!(format!(
                        "{name} can only have Hidden Power {required_type}{etc}."
                    ));
                }
                set.hp_type = required_type.into();
            }
        } else {
            required_ivs = event.perfect_ivs.unwrap_or(0);
        }
        if required_ivs != 0
            && let Some(ivs) = &set.ivs
        {
            let perfect = [ivs.hp, ivs.atk, ivs.def, ivs.spa, ivs.spd, ivs.spe]
                .iter()
                .filter(|iv| **iv >= 31)
                .count() as u32;
            if perfect < required_ivs {
                if fast {
                    return Some(Vec::new());
                }
                if event.perfect_ivs.is_some_and(|p| p != 0) {
                    problems.push(format!(
                        "{name} must have at least {required_ivs} perfect IVs{etc}."
                    ));
                }
            }
            if generation >= 3 && required_ivs >= 3 && set.hp_type == "Fighting" {
                fail!(format!(
                    "{name} can't use Hidden Power Fighting because it must have at least three \
                     perfect IVs{etc}."
                ));
            } else if generation >= 3
                && required_ivs >= 5
                && !set.hp_type.is_empty()
                && !["Dark", "Dragon", "Electric", "Steel", "Ice"].contains(&set.hp_type.as_str())
            {
                fail!(format!(
                    "{name} can only use Hidden Power Dark/Dragon/Electric/Steel/Ice because it \
                     must have at least 5 perfect IVs{etc}."
                ));
            }
        }
        if table.has("obtainablemoves") {
            let ss_max = set_sources.max_source_gen();
            let tradeback_eligible =
                generation == 2 && (species.generation == 1 || event_species.generation == 1);
            if ss_max != 0 && event.generation > ss_max && !tradeback_eligible {
                fail!(format!(
                    "{name} must not have moves only learnable in gen {ss_max}{etc}."
                ));
            }
            if event.from.as_deref() == Some("Gen 5 Dream World")
                && set_sources.dream_world_move_count > 1
            {
                problems.push(format!("{name} can only have one Dream World move."));
            }
        }
        if table.has("obtainableabilities") {
            if generation <= 5
                && let Some(abilities) = &event.abilities
                && abilities.len() == 1
                && !event.is_hidden
            {
                if species.name == event_species.name {
                    // Not evolved: the ability must match.
                    let required = self.ability(&abilities[0]).name.clone();
                    if set.ability != required {
                        fail!(format!("{name} must have {required}{etc}."));
                    }
                } else {
                    // Evolved: the event's ability slot.
                    let ability1 = self.ability(
                        event_species
                            .abilities
                            .get("1")
                            .map(String::as_str)
                            .unwrap_or_default(),
                    );
                    if ability1.generation != 0
                        && event.generation >= u32::from(ability1.generation)
                    {
                        let slot = if data::to_id(&abilities[0]) == ability1.id {
                            "1"
                        } else {
                            "0"
                        };
                        let required_name = species
                            .abilities
                            .get(slot)
                            .or_else(|| species.abilities.get("0"))
                            .cloned()
                            .unwrap_or_default();
                        let required = self.ability(&required_name).name.clone();
                        if set.ability != required {
                            let original = self.ability(&abilities[0]).name.clone();
                            fail!(format!(
                                "{name} must have {required}{because} from a {original} {} event.",
                                event_species.name
                            ));
                        }
                    }
                }
            }
            if let Some(hidden) = species.abilities.get("H") {
                let is_hidden = set.ability == *hidden;
                if !is_hidden && event.is_hidden && generation <= 8 {
                    fail!(format!("{name} must have its Hidden Ability{etc}."));
                }
                let can_use_ability_patch = generation >= 8 && self.mod_name != "gen8dlc1";
                if is_hidden && !event.is_hidden && !can_use_ability_patch {
                    fail!(format!("{name} must not have its Hidden Ability{etc}."));
                }
            }
        }
        if !problems.is_empty() {
            return Some(problems);
        }
        if let Some(gender) = &event.gender {
            set.gender = gender.clone();
        }
        None
    }
}
