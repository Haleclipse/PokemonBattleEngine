//! `RulesResolver`: a battle spec's rules, resolved.

use crate::spec::{BattleMode, BattleSpec, Generation};

use super::error::RuleError;
use super::format::FormatRules;
use super::generation::GenerationRules;
use super::mechanics::{ENGINE_MECHANIC_SUPPORT, SpecialMechanics};
use super::resolved::{ResolvedRules, RulesFingerprint};
use super::targeting::TargetingRules;
use super::topology::BattleTopology;
use super::type_chart::TypeChart;

pub struct RulesResolver;

impl RulesResolver {
    /// The rules of a battle under the engine's own free ruleset (`custom`, `FormatRules::custom`).
    pub fn resolve(spec: &BattleSpec) -> Result<ResolvedRules, RuleError> {
        if spec.format.as_str() != "custom" {
            return Err(RuleError::UnknownFormat(spec.format.to_string()));
        }
        Self::resolve_format(spec, &FormatRules::custom())
    }

    /// The rules of a battle under `format`'s switches (the session derives them from a real
    /// format's rule table, DESIGN.md §45.5).
    pub fn resolve_format(
        spec: &BattleSpec,
        format: &FormatRules,
    ) -> Result<ResolvedRules, RuleError> {
        let generation = GenerationRules::for_generation(spec.generation);

        if let Some(required) = format.required_generation
            && required != spec.generation
        {
            return Err(RuleError::GenerationMismatch {
                requested: spec.generation,
                required,
            });
        }

        if let Some(required) = format.required_mode
            && required != spec.mode
        {
            return Err(RuleError::ModeMismatch {
                requested: spec.mode,
                required,
            });
        }

        if spec.mode == BattleMode::Doubles && spec.generation < Generation::Gen3 {
            return Err(RuleError::ModeUnavailable {
                generation: spec.generation,
                mode: spec.mode,
            });
        }

        let topology = match spec.mode {
            BattleMode::Singles => BattleTopology::singles(),
            BattleMode::Doubles => BattleTopology::doubles(),
        };

        // A mechanic is exposed to battle choices only when both the ruleset allows it and the
        // engine has a semantic implementation. The skeleton intentionally keeps all four off
        // rather than consuming a once-per-battle resource without applying the mechanic.
        let special = SpecialMechanics {
            mega: ENGINE_MECHANIC_SUPPORT.mega
                && generation.capabilities.mega
                && format.mechanics.mega,
            z_move: ENGINE_MECHANIC_SUPPORT.z_move
                && generation.capabilities.z_move
                && format.mechanics.z_move,
            dynamax: ENGINE_MECHANIC_SUPPORT.dynamax
                && generation.capabilities.dynamax
                && format.mechanics.dynamax,
            tera: ENGINE_MECHANIC_SUPPORT.tera
                && generation.capabilities.tera
                && format.mechanics.tera,
        };

        let type_chart = TypeChart::for_generation(spec.generation);
        let canonical = format!(
            "{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}",
            spec.generation,
            spec.mode,
            spec.format,
            topology,
            generation.action_order,
            generation.damage,
            generation.stats,
            generation.status,
            generation.conditions,
            generation.hits,
            generation.residual,
            generation.faint,
            generation.update,
            generation.two_turn,
            generation.weather,
            type_chart,
            special,
            format.clauses,
            format.hp_report,
            format.maybe_trapped_by,
        );
        let fingerprint = RulesFingerprint(format!("rules:{:016x}", fnv1a64(canonical.as_bytes())));

        Ok(ResolvedRules {
            generation: spec.generation,
            mode: spec.mode,
            format: spec.format.clone(),
            topology,
            targeting: TargetingRules,
            action_order: generation.action_order,
            damage: generation.damage,
            stats: generation.stats,
            status: generation.status,
            conditions: generation.conditions,
            hits: generation.hits,
            residual: generation.residual,
            faint: generation.faint,
            update: generation.update,
            two_turn: generation.two_turn,
            weather: generation.weather,
            type_chart,
            special,
            clauses: format.clauses,
            hp_report: format.hp_report,
            maybe_trapped_by: format.maybe_trapped_by.clone(),
            fingerprint,
        })
    }
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}
