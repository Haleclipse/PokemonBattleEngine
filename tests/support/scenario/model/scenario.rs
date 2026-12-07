//! The scenario as written: its battle, teams, sets, script and the preview's answers.

use std::collections::BTreeMap;

use pokemon_battle_engine::dex::{Nature, PokemonSet, StatSpread};
use pokemon_battle_engine::format::{Stats, TeamSet};
use pokemon_battle_engine::spec::Generation;
use pokemon_battle_engine::state::Gender;
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
pub struct Scenario {
    pub schema: u32,
    pub id: String,
    pub battle: ScenarioBattle,
    pub teams: ScenarioTeams,
    /// A real format's Team Preview answers (`team 3142`; none: the declared order), M9.4.
    #[serde(default)]
    pub preview: Option<PreviewAnswers>,
    pub script: Vec<ScriptTurn>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ScenarioBattle {
    pub generation: u8,
    pub mode: String,
    #[serde(default)]
    pub format: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ScenarioTeams {
    pub p1: Vec<ScenarioSet>,
    pub p2: Vec<ScenarioSet>,
}

pub(in crate::support::scenario) fn default_level() -> u8 {
    100
}

#[derive(Debug, Clone, Deserialize)]
pub struct ScenarioSet {
    #[serde(default)]
    pub label: Option<String>,
    pub species: String,
    #[serde(default)]
    pub ability: Option<String>,
    #[serde(default)]
    pub item: Option<String>,
    #[serde(default = "default_level")]
    pub level: u8,
    #[serde(default)]
    pub nature: Option<String>,
    #[serde(default)]
    pub evs: Option<BTreeMap<String, u8>>,
    #[serde(default)]
    pub ivs: Option<BTreeMap<String, u8>>,
    pub moves: Vec<String>,
    #[serde(default)]
    pub happiness: Option<u8>,
    /// Showdown `M` / `F` / `N`; when the set names none, the replay takes the one Showdown drew
    /// from its log (`with_oracle_genders`).
    #[serde(default)]
    pub gender: Option<String>,
    /// Showdown `teraType`: the type Terastallization gives (Gen 9); `None` = the species' first
    /// type.
    #[serde(default, rename = "teraType")]
    pub tera_type: Option<String>,
    /// Showdown `dynamaxLevel` (Gen 8, DESIGN.md §44.5): 0-10; `None` = 10.
    #[serde(default, rename = "dynamaxLevel")]
    pub dynamax_level: Option<u8>,
    /// Showdown `hpType` (a real format's set, M9.4).
    #[serde(default, rename = "hpType")]
    pub hp_type: Option<String>,
    #[serde(default)]
    pub shiny: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ScriptTurn {
    #[serde(default)]
    pub p1: Option<String>,
    #[serde(default)]
    pub p2: Option<String>,
}

/// Team Preview's answers: each side's choice, and whether both accepted the open team sheets
/// (`Open Team Sheets`; DESIGN.md §47.0 item 14).
#[derive(Debug, Clone, Deserialize)]
pub struct PreviewAnswers {
    #[serde(default)]
    pub p1: Option<String>,
    #[serde(default)]
    pub p2: Option<String>,
    #[serde(default)]
    pub open_team_sheets: bool,
}

pub(in crate::support::scenario) fn spread(
    map: &Option<BTreeMap<String, u8>>,
    default: u8,
) -> StatSpread {
    let get = |key: &str| {
        map.as_ref()
            .and_then(|m| m.get(key).copied())
            .unwrap_or(default)
    };
    StatSpread {
        hp: get("hp"),
        atk: get("atk"),
        def: get("def"),
        spa: get("spa"),
        spd: get("spd"),
        spe: get("spe"),
    }
}

impl ScenarioSet {
    pub fn to_set(&self) -> PokemonSet {
        PokemonSet {
            species: self.species.clone(),
            level: self.level,
            nature: self
                .nature
                .as_deref()
                .and_then(Nature::from_name)
                .unwrap_or(Nature::Hardy),
            evs: spread(&self.evs, 0),
            ivs: spread(&self.ivs, 31),
            ability: self.ability.clone(),
            item: self.item.clone(),
            moves: self.moves.clone(),
            happiness: self.happiness.unwrap_or(255),
            gender: self.gender.as_deref().and_then(|gender| match gender {
                "M" => Some(Gender::Male),
                "F" => Some(Gender::Female),
                "N" => Some(Gender::Genderless),
                _ => None,
            }),
            tera_type: self
                .tera_type
                .as_deref()
                .and_then(pokemon_battle_engine::dex::PokemonType::from_name),
            dynamax_level: self.dynamax_level.unwrap_or(10),
            hp_type: None,
        }
    }
}

impl ScenarioSet {
    /// The set as a player registers it under a real format (Showdown's `name` is the label).
    pub fn to_team_set(&self) -> TeamSet {
        let stats = |map: &Option<BTreeMap<String, u8>>, default: i32| {
            map.as_ref().map(|map| {
                let get = |key: &str| map.get(key).map_or(default, |v| i32::from(*v));
                Stats {
                    hp: get("hp"),
                    atk: get("atk"),
                    def: get("def"),
                    spa: get("spa"),
                    spd: get("spd"),
                    spe: get("spe"),
                }
            })
        };
        TeamSet {
            name: self.label.clone().unwrap_or_else(|| self.species.clone()),
            species: self.species.clone(),
            item: self.item.clone().unwrap_or_default(),
            ability: self.ability.clone().unwrap_or_default(),
            moves: self.moves.clone(),
            nature: self.nature.clone().unwrap_or_default(),
            gender: self.gender.clone().unwrap_or_default(),
            evs: stats(&self.evs, 0),
            ivs: stats(&self.ivs, 31),
            level: u32::from(self.level),
            shiny: self.shiny,
            happiness: self.happiness.map(f64::from),
            hp_type: self.hp_type.clone().unwrap_or_default(),
            gigantamax: false,
            tera_type: self.tera_type.clone().unwrap_or_default(),
        }
    }
}

pub fn generation(number: u8) -> Generation {
    match number {
        1 => Generation::Gen1,
        2 => Generation::Gen2,
        3 => Generation::Gen3,
        4 => Generation::Gen4,
        5 => Generation::Gen5,
        6 => Generation::Gen6,
        7 => Generation::Gen7,
        8 => Generation::Gen8,
        9 => Generation::Gen9,
        other => panic!("unsupported generation {other}"),
    }
}
