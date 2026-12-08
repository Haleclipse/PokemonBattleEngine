//! `GenerationRules`: a generation's profile, its families put together (`for_generation`).

use crate::rules::UpdateRules;
use crate::spec::Generation;

use super::action_order::ActionOrderRules;
use super::conditions::ConditionRules;
use super::damage::DamageRules;
use super::faint::FaintRules;
use super::hits::HitRules;
use super::residual::ResidualRules;
use super::stats::StatRules;
use super::status::StatusRules;
use super::two_turn::TwoTurnRules;
use super::weather::WeatherRules;
use super::{
    action_order, conditions, damage, faint, hits, residual, stats, status, two_turn, weather,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GenerationCapabilities {
    pub mega: bool,
    pub z_move: bool,
    pub dynamax: bool,
    pub tera: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GenerationRules {
    pub damage: DamageRules,
    pub stats: StatRules,
    pub status: StatusRules,
    pub conditions: ConditionRules,
    pub hits: HitRules,
    pub residual: ResidualRules,
    pub faint: FaintRules,
    pub update: UpdateRules,
    pub two_turn: TwoTurnRules,
    pub weather: WeatherRules,
    pub action_order: ActionOrderRules,
    pub capabilities: GenerationCapabilities,
}

impl GenerationRules {
    /// Generation profiles are resolved before battle execution. The values here are intentionally
    /// explicit so later corrections stay localized instead of becoming scattered `if gen >= ...`
    /// branches throughout move and ability implementations.
    pub fn for_generation(generation: Generation) -> Self {
        Self {
            damage: damage::resolve(generation),
            stats: stats::resolve(generation),
            status: status::resolve(generation),
            conditions: conditions::resolve(generation),
            hits: hits::resolve(generation),
            residual: residual::resolve(generation),
            faint: faint::resolve(generation),
            update: UpdateRules::for_generation(generation),
            two_turn: two_turn::resolve(generation),
            weather: weather::resolve(generation),
            action_order: action_order::resolve(generation),
            capabilities: capabilities(generation),
        }
    }
}

/// The gimmicks the generation's battles have at all.
fn capabilities(generation: Generation) -> GenerationCapabilities {
    GenerationCapabilities {
        mega: matches!(generation, Generation::Gen6 | Generation::Gen7),
        z_move: generation == Generation::Gen7,
        dynamax: generation == Generation::Gen8,
        tera: generation == Generation::Gen9,
    }
}
