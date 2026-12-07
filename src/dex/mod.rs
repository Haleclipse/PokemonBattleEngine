//! The dex (DESIGN.md §27): each generation's moves, abilities, items and species, resolved
//! from the committed `@pkmn/data` snapshot. `model` is what the engine reads, `resolver` builds
//! it (behavior per generation, support classification), `ResolvedDex` looks it up by id and
//! by name, `sets` turns a team file's Pokémon into battle state.

mod gimmicks;
mod model;
mod resolver;
mod sets;
mod types;

pub use gimmicks::{
    MaxMove, ZConversion, ZStatusEffect, max_move_for, max_move_power, z_conversion, z_move_power,
};
pub use model::{
    BaseStats, ChargeSkip, EffectChance, FixedDamage, FollowUp, FormeKind, MoveCategory, MoveFlags,
    MultiHit, Ohko, PrimaryEffect, Recoil, ResolvedAbility, ResolvedItem, ResolvedMove,
    ResolvedSpecies, Retaliation, SecondaryEffect, SecondaryEffectSpec, SecondaryRequirement,
    SecondaryTarget, SecondaryTrigger, SelfDestruct, SelfSwitch, StatSources, StatusMoveEffect,
    SupportSummary, TwoTurnSpec,
};
pub use resolver::DexResolver;
pub use sets::{
    Nature, PokemonSet, SetError, StatSpread, build_pokemon, calculate_stats, pp_with_ups,
};
pub use types::PokemonType;
mod hash;
mod resolved;

pub(crate) use hash::fnv1a64;
pub use resolved::{HIDDEN_FORMES, ResolvedDex};
